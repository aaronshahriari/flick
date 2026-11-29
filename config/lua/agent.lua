-- Reply to coding agents running in Rex.
--
-- `flick agent watch [HOST]` opens this picker when an agent finishes or
-- needs you, as `flick open agent <key>`. The key names a file in
-- ~/.cache/flick/agents/ that the watcher wrote: the agent's last reply, where
-- it runs, and the Rex block to send to. This module only reads that file and
-- sends the reply back through Rex.
--
--   require("agent").setup()
--
-- Pane geometry and keys can be changed from init.lua:
--   flick.setup { pickers = { agent = { preview = { height = 0.8 }, keys = {...} } } }

local M = {}

local DIR = flick.cache_dir .. "/agents"

local function load(key)
  if not key or key:find("[/\\]") then return nil end
  return flick.json.read(DIR .. "/" .. key .. ".json")
end

local function basename(p)
  return p and (p:match("([^/]+)/*$") or p) or "?"
end

-- What the badge says: the harness when it's done, else what it's waiting for.
local STATE = {
  error = "error",
  blocked = "needs you",
  question = "needs an answer",
  permission = "needs permission",
}

-- /home/me/x and /Users/me/x read as ~/x. A remote host shows as host:~/x.
local function tidy(path)
  path = path or "?"
  path = path:gsub("^/home/[^/]+", "~"):gsub("^/Users/[^/]+", "~")
  return path
end

local function header(ctx)
  local a = load(ctx.arg)
  if not a then
    return { title = "Nothing to show", subtitle = tostring(ctx.arg) }
  end
  local where = tidy(a.cwd)
  if a.host and a.host ~= "" then where = a.host .. ":" .. where end
  return {
    title = (a.name and a.name ~= "") and a.name or basename(a.cwd),
    subtitle = where,
    badge = STATE[a.kind] or STATE[a.state] or a.harness or "agent",
  }
end

local function preview(_, ctx)
  local a = load(ctx.arg)
  local md = a and a.markdown
  if not md or md == "" then md = "_No reply to show._" end
  return { markdown = md }
end

local function rex(a, method_args)
  local argv = { a.rex or "rex" } -- the watcher's rex: launchd's PATH may not have it
  if a.host and a.host ~= "" then
    argv[#argv + 1] = "-S"
    argv[#argv + 1] = a.host
  end
  argv[#argv + 1] = "api"
  argv[#argv + 1] = "call"
  argv[#argv + 1] = "block.event"
  argv[#argv + 1] = "-"
  local _, code, err = flick.run(argv, { input = flick.json.encode(method_args) })
  if code ~= 0 then error("rex: " .. flick.trim(err ~= "" and err or ("exit " .. code)), 0) end
end

-- Rex's paste event wraps the text in bracketed paste when the program asked
-- for it, so the whole reply arrives as one message. Then one Enter.
-- An error keeps the popup and the draft.
local function send(_, ctx)
  local a = load(ctx.arg)
  if not a or not a.block_id then error("no agent for " .. tostring(ctx.arg), 0) end
  local base = { session_id = a.session_id, block_id = a.block_id }
  rex(a, {
    session_id = base.session_id,
    block_id = base.block_id,
    event = { type = "paste", payload = { text = ctx.input } }
  })
  rex(a, {
    session_id = base.session_id,
    block_id = base.block_id,
    event = { type = "key", payload = { key = "enter" } }
  })
end

M.spec = {
  prompt = "❯",
  window = { width = 760, height = 620, position = "center" },
  -- Its own `visible`: the global `preview.visible` is usually about list pickers.
  preview_window = { position = "above", scroll = true, visible = true },
  header = header,
  preview = preview,
  input = { mode = "compose", newline = "shift-enter", placeholder = "Reply…" },
  keys = {
    ["ctrl-n"] = "preview_down",
    ["ctrl-p"] = "preview_up",
    -- Karabiner can turn Ctrl into Cmd on macOS. Super-n/p on Linux.
    ["cmd-n"] = "preview_down",
    ["cmd-p"] = "preview_up",
    ["pagedown"] = "preview_page_down",
    ["pageup"] = "preview_page_up",
  },
  actions = {
    enter = { label = "send", run = send },
    ["ctrl-r"] = { label = "refresh", run = function(_, ctx) ctx:refresh() end },
  },
}

function M.setup(spec)
  local picker = {}
  for k, v in pairs(M.spec) do picker[k] = v end
  for k, v in pairs(spec or {}) do picker[k] = v end
  flick.picker("agent", picker)
end

return M
