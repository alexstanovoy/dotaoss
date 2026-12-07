-- Self-contained pure-Lua 5.1 JSON encoder/decoder matching the dkjson API
-- (`encode`, `decode`, `null`, `version`, `quotestring`, `addnewline`, `use_lpeg`).

local type, tostring, tonumber, pairs, next, pcall, error =
    type, tostring, tonumber, pairs, next, pcall, error
local floor, huge = math.floor, math.huge
local byte, char, find, format, gsub, match, sub =
    string.byte, string.char, string.find, string.format, string.gsub, string.match, string.sub
local concat = table.concat
local setmetatable = setmetatable

local MAX_DEPTH = 64

local json = {
    version = "dkjson 2.6",
    null = setmetatable({}, {
        __tojson = function() return "null" end,
    }),
}

local escape_map = {
    ['"'] = '\\"',
    ['\\'] = '\\\\',
    ['\b'] = '\\b',
    ['\f'] = '\\f',
    ['\n'] = '\\n',
    ['\r'] = '\\r',
    ['\t'] = '\\t',
}

local function escape_char(c)
    local mapped = escape_map[c]
    if mapped then return mapped end
    return format("\\u%04x", byte(c))
end

local function quotestring(value)
    return '"' .. gsub(tostring(value), '[%z\1-\31"\\]', escape_char) .. '"'
end
json.quotestring = quotestring

local function addnewline(state)
    if state.indent then
        state.bufferlen = state.bufferlen + 1
        state.buffer[state.bufferlen] = "\n" .. string.rep("  ", state.level or 0)
    end
end
json.addnewline = addnewline

local function is_array(tbl)
    local max_idx, count = 0, 0
    for k in pairs(tbl) do
        if type(k) ~= "number" or k < 1 or floor(k) ~= k then
            return false, 0
        end
        if k > max_idx then max_idx = k end
        count = count + 1
    end
    if max_idx > count * 2 + 10 then
        return false, 0
    end
    return true, max_idx
end

local function encode_value(value, buf, depth, seen)
    if value == nil or value == json.null then
        buf[#buf + 1] = "null"
        return
    end
    local kind = type(value)
    if kind == "boolean" then
        buf[#buf + 1] = value and "true" or "false"
    elseif kind == "number" then
        if value ~= value or value == huge or value == -huge then
            buf[#buf + 1] = "null"
        else
            buf[#buf + 1] = format("%.17g", value)
        end
    elseif kind == "string" then
        buf[#buf + 1] = quotestring(value)
    elseif kind == "table" then
        if depth > MAX_DEPTH then
            error("json encode: maximum nesting depth exceeded")
        end
        if seen[value] then
            error("json encode: circular reference")
        end
        seen[value] = true
        local array, n = is_array(value)
        if array and (n > 0 or next(value) == nil) then
            buf[#buf + 1] = "["
            for i = 1, n do
                if i > 1 then buf[#buf + 1] = "," end
                encode_value(value[i], buf, depth + 1, seen)
            end
            buf[#buf + 1] = "]"
        else
            buf[#buf + 1] = "{"
            local first = true
            for k, v in pairs(value) do
                if type(k) == "string" or type(k) == "number" then
                    if not first then buf[#buf + 1] = "," end
                    first = false
                    buf[#buf + 1] = quotestring(tostring(k))
                    buf[#buf + 1] = ":"
                    encode_value(v, buf, depth + 1, seen)
                end
            end
            buf[#buf + 1] = "}"
        end
        seen[value] = nil
    else
        error("json encode: unsupported type " .. kind)
    end
end

function json.encode(value, state)
    local buf = (state and state.buffer) or {}
    local start = (state and state.bufferlen) or #buf
    if state and state.buffer then
        local out = {}
        encode_value(value, out, 1, {})
        for i = 1, #out do
            start = start + 1
            buf[start] = out[i]
        end
        state.bufferlen = start
        return true
    end
    encode_value(value, buf, 1, {})
    return concat(buf)
end

local function utf8_encode(cp)
    if cp <= 0x7F then
        return char(cp)
    elseif cp <= 0x7FF then
        return char(0xC0 + floor(cp / 64), 0x80 + (cp % 64))
    elseif cp <= 0xFFFF then
        return char(
            0xE0 + floor(cp / 4096),
            0x80 + (floor(cp / 64) % 64),
            0x80 + (cp % 64)
        )
    elseif cp <= 0x10FFFF then
        return char(
            0xF0 + floor(cp / 262144),
            0x80 + (floor(cp / 4096) % 64),
            0x80 + (floor(cp / 64) % 64),
            0x80 + (cp % 64)
        )
    end
    return "?"
end

local unescape_map = {
    ['"'] = '"',
    ['\\'] = '\\',
    ['/'] = '/',
    ['b'] = '\b',
    ['f'] = '\f',
    ['n'] = '\n',
    ['r'] = '\r',
    ['t'] = '\t',
}

local function skip_ws(str, pos)
    local _, e = find(str, "^[ \t\r\n]*", pos)
    return (e or pos - 1) + 1
end

local function parse_string(str, pos)
    local parts = {}
    local i = pos + 1
    local len = #str
    while i <= len do
        local s, e = find(str, '[\\"]', i)
        if not s then
            return nil, pos, "unterminated string"
        end
        if s > i then
            parts[#parts + 1] = sub(str, i, s - 1)
        end
        local ch = sub(str, s, s)
        if ch == '"' then
            return concat(parts), e + 1
        end
        local esc = sub(str, s + 1, s + 1)
        if esc == "" then
            return nil, s, "unterminated escape"
        end
        local simple = unescape_map[esc]
        if simple then
            parts[#parts + 1] = simple
            i = s + 2
        elseif esc == "u" then
            local hex = sub(str, s + 2, s + 5)
            local cp = tonumber(hex, 16)
            if #hex ~= 4 or not cp then
                return nil, s, "invalid unicode escape"
            end
            i = s + 6
            if cp >= 0xD800 and cp <= 0xDBFF and sub(str, i, i + 1) == "\\u" then
                local low = tonumber(sub(str, i + 2, i + 5), 16)
                if low and low >= 0xDC00 and low <= 0xDFFF then
                    cp = 0x10000 + (cp - 0xD800) * 1024 + (low - 0xDC00)
                    i = i + 6
                end
            end
            parts[#parts + 1] = utf8_encode(cp)
        else
            return nil, s, "invalid escape sequence"
        end
    end
    return nil, pos, "unterminated string"
end

local parse_value

local function parse_array(str, pos, nullval, objmeta, arrmeta, depth)
    if depth > MAX_DEPTH then
        return nil, pos, "maximum nesting depth exceeded"
    end
    local arr = arrmeta and setmetatable({}, arrmeta) or {}
    local i = skip_ws(str, pos + 1)
    if sub(str, i, i) == "]" then
        return arr, i + 1
    end
    local n = 0
    while true do
        local val, next_pos, err = parse_value(str, i, nullval, objmeta, arrmeta, depth + 1)
        if err then return nil, next_pos, err end
        n = n + 1
        arr[n] = val
        i = skip_ws(str, next_pos)
        local ch = sub(str, i, i)
        if ch == "]" then
            return arr, i + 1
        elseif ch == "," then
            i = skip_ws(str, i + 1)
        else
            return nil, i, "expected ',' or ']' in array"
        end
    end
end

local function parse_object(str, pos, nullval, objmeta, arrmeta, depth)
    if depth > MAX_DEPTH then
        return nil, pos, "maximum nesting depth exceeded"
    end
    local obj = objmeta and setmetatable({}, objmeta) or {}
    local i = skip_ws(str, pos + 1)
    if sub(str, i, i) == "}" then
        return obj, i + 1
    end
    while true do
        if sub(str, i, i) ~= '"' then
            return nil, i, "expected string key in object"
        end
        local key, next_pos, err = parse_string(str, i)
        if err then return nil, next_pos, err end
        i = skip_ws(str, next_pos)
        if sub(str, i, i) ~= ":" then
            return nil, i, "expected ':' after object key"
        end
        i = skip_ws(str, i + 1)
        local val
        val, next_pos, err = parse_value(str, i, nullval, objmeta, arrmeta, depth + 1)
        if err then return nil, next_pos, err end
        obj[key] = val
        i = skip_ws(str, next_pos)
        local ch = sub(str, i, i)
        if ch == "}" then
            return obj, i + 1
        elseif ch == "," then
            i = skip_ws(str, i + 1)
        else
            return nil, i, "expected ',' or '}' in object"
        end
    end
end

parse_value = function(str, pos, nullval, objmeta, arrmeta, depth)
    local i = skip_ws(str, pos)
    local ch = sub(str, i, i)
    if ch == "" then
        return nil, i, "unexpected end of input"
    elseif ch == '"' then
        return parse_string(str, i)
    elseif ch == "{" then
        return parse_object(str, i, nullval, objmeta, arrmeta, depth)
    elseif ch == "[" then
        return parse_array(str, i, nullval, objmeta, arrmeta, depth)
    elseif sub(str, i, i + 3) == "true" then
        return true, i + 4
    elseif sub(str, i, i + 4) == "false" then
        return false, i + 5
    elseif sub(str, i, i + 3) == "null" then
        return nullval, i + 4
    else
        local num_str = match(str, "^-?%d+%.?%d*[eE]?[+-]?%d*", i)
        if num_str and #num_str > 0 then
            local num = tonumber(num_str)
            if num ~= nil then
                return num, i + #num_str
            end
        end
        return nil, i, "unexpected token at position " .. tostring(i)
    end
end

function json.decode(str, pos, nullval, objectmeta, arraymeta)
    if type(str) ~= "string" then
        return nil, 1, "string expected"
    end
    return parse_value(str, pos or 1, nullval, objectmeta, arraymeta, 1)
end

function json.use_lpeg()
    return json
end

return json
