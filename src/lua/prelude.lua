-- Loaded before the user's init.lua. Everything the config sees as `flick.*`
-- that doesn't need Rust lives here.
local flick = flick

flick._setup = {}
flick._pickers = {}
flick._order = {}
flick._binds = {}

--- Global options: theme, window, preview, keys, footer. Can be called more
--- than once; later calls override earlier keys (shallow merge).
function flick.setup(opts)
  for k, v in pairs(opts or {}) do
    flick._setup[k] = v
  end
end

--- Register (or replace) a picker.
function flick.picker(name, spec)
  assert(type(name) == "string", "flick.picker: name must be a string")
  assert(type(spec) == "table", "flick.picker: spec must be a table")
  if not flick._pickers[name] then
    table.insert(flick._order, name)
  end
  flick._pickers[name] = spec
  return spec
end

--- Bind a global hotkey to a picker, e.g. flick.bind("hyper+g", "web").
--- "hyper" expands to cmd+ctrl+alt.
function flick.bind(hotkey, picker)
  table.insert(flick._binds, { hotkey, picker })
end

-- Context handed to actions and previews. Methods record what the action wants
-- the UI to do once it returns.
local Ctx = {}
Ctx.__index = Ctx
function Ctx:keep_open() self._keep_open = true end
function Ctx:set_query(q) self._query = q; self._keep_open = true end
function Ctx:refresh() self._refresh = true; self._keep_open = true end
function Ctx:open(picker, query) self._open = picker; self._open_query = query end
function flick._ctx(t) return setmetatable(t, Ctx) end

--- Used when a picker has no `enter` action: do the obvious thing with the
--- common fields.
function flick._default_enter(item, ctx)
  if item == nil then return end
  if item.url then return flick.open(item.url) end
  if item.path then return flick.open(item.path) end
  if item.cmd then return flick.spawn(item.cmd) end
end

-- print() goes to the log file instead of a stdout nobody is reading.
print = function(...)
  local parts = {}
  for i = 1, select("#", ...) do
    parts[#parts + 1] = tostring((select(i, ...)))
  end
  flick.log(table.concat(parts, "\t"))
end

-- Small string helpers that Lua's stdlib lacks.
function flick.trim(s) return (s:gsub("^%s+", ""):gsub("%s+$", "")) end
function flick.starts_with(s, p) return s:sub(1, #p) == p end
function flick.ends_with(s, p) return p == "" or s:sub(-#p) == p end
function flick.split(s, sep)
  local out, pattern = {}, "([^" .. (sep or "%s") .. "]+)"
  for part in s:gmatch(pattern) do out[#out + 1] = part end
  return out
end

--- Walk a table tree depth-first, calling fn on every table node. Array
--- children are visited in order, so e.g. bookmark folders keep their order.
function flick.walk(node, fn)
  if type(node) ~= "table" then return end
  fn(node)
  for _, child in ipairs(node) do
    if type(child) == "table" then flick.walk(child, fn) end
  end
  for k, child in pairs(node) do
    if type(k) ~= "number" and type(child) == "table" then flick.walk(child, fn) end
  end
end
