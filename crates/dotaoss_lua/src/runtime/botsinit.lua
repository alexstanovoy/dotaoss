local getfenv, setfenv, setmetatable = getfenv, setfenv, setmetatable

local function init(environment, defaults)
    return setmetatable(environment, { __index = defaults })
end

local function create()
    local environment = init({}, getfenv(2))
    setfenv(2, environment)
    return environment
end

return {
    CreateGeneric = create,
    CreateGenericMode = create,
    InitGenericMode = init,
    InitGenericAbilityItemUsage = init,
}
