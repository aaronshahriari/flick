-- flick agent watcher. A Rex script, run on the machine where flick runs:
--
--   flick agent watch [HOST]
--
-- which is `rex [-S HOST] do --all <this> cache=… flick=… rex=… [host=HOST]`. Rex runs
-- the script locally even when the server is remote, so `flick open` lands
-- here and `rex cp` pulls the hook's file across.
--
-- When an agent in any terminal reports done, error, or blocked on a
-- permission or a question (OSC 7501), copy the file its harness hook wrote
-- (~/.cache/flick/agents/<block>.json on the agent's machine) into the local
-- cache, add where to send replies, and open flick's agent picker on it.
-- Terminals without a hook file are ignored.

local host = rex.args.host -- nil: the default server
local cache = assert(rex.args.cache, "cache= is required")
local flick = rex.args.flick or "flick"
local rexbin = rex.args.rex or "rex" -- the picker sends replies with the same one
local tag = host and host:gsub("[^%w%-]", "_") or "local"

local function rex_argv(...)
  local argv = { rexbin }
  if host then
    argv[#argv + 1] = "-S"
    argv[#argv + 1] = host
  end
  for _, a in ipairs({ ... }) do
    argv[#argv + 1] = a
  end
  return argv
end

local function read_json(path)
  local f = io.open(path, "r")
  if not f then return nil end
  local s = f:read("*a")
  f:close()
  local ok, v = pcall(rex.json.decode, s)
  return ok and v or nil
end

local function write_json(path, v)
  local tmp = path .. ".tmp"
  local f = assert(io.open(tmp, "w"))
  f:write(rex.json.encode(v))
  f:close()
  assert(os.rename(tmp, path))
end

-- Fetch the hook's file for a block. nil if the terminal has no hook.
local function fetch(id)
  local tmp = cache .. "/.fetch-" .. tag .. "-" .. id .. ".json"
  local r = rex.exec(rex_argv("cp", ":.cache/flick/agents/" .. id .. ".json", tmp))
  if not r or not r.ok then return nil end
  local data = read_json(tmp)
  os.remove(tmp)
  return data
end

local function wants(r)
  return r.state == "done"
    or r.state == "error"
    or (r.state == "blocked" and (r.kind == "permission" or r.kind == "question"))
end

local last_state = {} -- block -> state, so only a change of state opens flick
local last_at = {} -- block -> `at` of the file we last opened

rex.on("terminal.program_status_changed", function(ctx, ev)
  local r = ev.record or {}
  local block = ctx.block_id
  local was = last_state[block]
  last_state[block] = r.state
  if not wants(r) or was == r.state then return end

  local id = block:gsub("^block:", "")
  local data = fetch(id)
  -- The status can beat the hook's write. A file we've already shown is
  -- from the turn before, so give the hook a moment. Blocked agents don't
  -- write a new file, so take what's there.
  if r.state ~= "blocked" then
    for _ = 1, 10 do
      if data and data.at ~= last_at[block] then break end
      rex.sleep(0.3)
      data = fetch(id)
    end
  end
  if not data then return end
  last_at[block] = data.at

  data.host = host or ""
  data.rex = rexbin
  data.session_id = ctx.session_id
  data.block_id = block
  data.state = r.state
  data.kind = r.kind
  local key = tag .. "--" .. id
  write_json(cache .. "/" .. key .. ".json", data)

  local out = rex.exec({ flick, "open", "agent", key })
  if not out or not out.ok then
    rex.log("flick open failed: " .. tostring(out and out.stderr))
  end
end)

print(("flick agent watch: %s, cache %s"):format(host or "local server", cache))
