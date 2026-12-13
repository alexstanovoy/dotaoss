local class = ...
local getmetatable, rawget, type = getmetatable, rawget, type

return function(ability, key)
    local method = rawget(class, key)
    if method ~= nil then return method end
    local meta = getmetatable(class)
    local index = type(meta) == "table" and rawget(meta, "__index")
    if type(index) == "function" then return index(ability, key) end
    if type(index) == "table" then return index[key] end
end
