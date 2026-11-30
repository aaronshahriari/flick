-- Clipboard history.
--
-- macOS: `flick clip service on` records the clipboard from login on, into
-- ~/.local/state/flick/clipboard-history.json. Enter copies the entry back;
-- set clip.opts.paste = true to paste it into the app you were in as well
-- (Flick needs Accessibility for that).
--
-- Linux: Omarchy already watches the clipboard and writes
-- ~/.local/state/omarchy/clipboard-history.json. This lists that file and
-- hands the entry to Omarchy's own paste and open commands.
--
--   local clip = require("clip")
--   clip.opts.paste = true -- macOS
--   clip.setup()

local M = {}

local MAC = flick.os == "macos"
local state = os.getenv("XDG_STATE_HOME") or (flick.home .. "/.local/state")

M.opts = {
  -- The history file. Default: flick's on macOS, Omarchy's on Linux.
  history = nil,
  -- macOS: Enter pastes into the app in front instead of only copying.
  paste = false,
}

local function history()
  return M.opts.history
    or (MAC and ((flick.state_dir or (state .. "/flick")) .. "/clipboard-history.json")
      or (state .. "/omarchy/clipboard-history.json"))
end

local TITLE_LIMIT = 160
local MATCH_LIMIT = 2000

local function one_line(s, limit)
  s = flick.trim((s:gsub("%s+", " ")))
  if #s > limit then
    s = s:sub(1, limit)
  end
  return s
end

local function unescape(s)
  return (s:gsub("%%(%x%x)", function(h)
    return string.char(tonumber(h, 16))
  end))
end

-- Copied files arrive as one file:// URI per line. Show the name, not the URI.
local function file_paths(text)
  local paths = {}
  for line in text:gmatch("[^\r\n]+") do
    local path = line:match("^%s*file://localhost(.+)") or line:match("^%s*file://(.+)")
    if not path or path:sub(1, 1) ~= "/" then
      return nil
    end
    paths[#paths + 1] = unescape(flick.trim(path))
  end
  return #paths > 0 and paths or nil
end

-- A single copied image file (screenshot tools like Macshot copy the PNG
-- they saved, not the pixels) shows as an image while the file is there.
local IMAGE_EXT = { png = true, jpg = true, jpeg = true, gif = true, webp = true, bmp = true, tif = true, tiff = true }

local function image_file(paths)
  if not paths or #paths ~= 1 then
    return nil
  end
  local ext = (paths[1]:match("%.(%w+)$") or ""):lower()
  if IMAGE_EXT[ext] and flick.exists(paths[1]) then
    return paths[1]
  end
end

local function file_label(paths)
  if #paths == 1 then
    return paths[1]:match("([^/]+)/?$") or paths[1]
  end
  return #paths .. " files"
end

-- Omarchy writes a label (capturedAt); flick writes Unix seconds (time).
local function when(entry)
  if entry.capturedAt then
    return entry.capturedAt
  end
  if type(entry.time) == "number" then
    return os.date("%A %H:%M", entry.time)
  end
end

local function image_title(entry)
  local at = when(entry)
  if entry.mime == "image/png" and not MAC then
    return at and ("Screenshot, " .. at) or "Screenshot"
  end
  return at and ("Image, " .. at) or "Image"
end

function M.items()
  local data = flick.json.read(history())
  if type(data) ~= "table" then
    return {}
  end

  local items = {}
  for i, entry in ipairs(data) do
    local index = i - 1 -- the paste commands look the entry up by this index
    if entry.type == "text" and type(entry.text) == "string" and entry.text:match("%S") then
      local files = file_paths(entry.text)
      local image = image_file(files)
      local label = files and file_label(files)
      local title = label or one_line(entry.text, TITLE_LIMIT)
      items[#items + 1] = {
        title = title ~= "" and title or "(blank)",
        kind = files and "files" or "text",
        index = index,
        text = entry.text,
        files = files,
        when = when(entry),
        match = files and table.concat(files, " ") or one_line(entry.text, MATCH_LIMIT),
        badge = image and "img" or files and (#files == 1 and "file" or "files") or nil,
        icon = image,
        image = image,
      }
    elseif entry.type == "image" and type(entry.path) == "string" and entry.path ~= "" then
      items[#items + 1] = {
        title = image_title(entry),
        subtitle = entry.mime,
        kind = "image",
        index = index,
        mime = entry.mime or "image/png",
        path = entry.path,
        icon = entry.path,
        when = when(entry),
        badge = "img",
      }
    end
  end
  return items
end

-- ── macOS: flick clip copy/paste/delete ─────────────────────────────────

local function flick_clip(cmd, item)
  local out, code, err = flick.run({ flick.exe or "flick", "clip", cmd, tostring(item.index) })
  if code ~= 0 then
    error(flick.trim(err ~= "" and err or out), 0)
  end
end

local function open_item(item)
  if item.kind == "image" then
    return flick.open(item.path)
  end
  if item.files then
    return flick.open(item.files[1])
  end
  local url = flick.trim(item.text)
  if url:match("^%a[%w+.-]*://%S+$") then
    return flick.open(url)
  end
end

-- ── Linux: Omarchy's commands ───────────────────────────────────────────

local function omarchy(item, how)
  if item.kind == "image" then
    local args = { "omarchy-clipboard-paste-file" }
    if how == "copy" then
      args[#args + 1] = "--copy-only"
    end
    args[#args + 1] = item.mime
    args[#args + 1] = item.path
    flick.spawn(args)
    return
  end
  local args = { "omarchy-clipboard-paste-text", "--history-index", tostring(item.index) }
  if how == "copy" then
    args[#args + 1] = "--copy-only"
  else
    args[#args + 1] = "--shift-insert"
  end
  flick.spawn(args)
end

local function run(item, how)
  if not item then
    return
  end
  if not MAC then
    return omarchy(item, how)
  end
  if how == "paste" and M.opts.paste then
    -- Detached: it presses ⌘V once the popup is gone.
    flick.spawn({ flick.exe or "flick", "clip", "paste", tostring(item.index) })
  else
    flick_clip("copy", item)
  end
end

M.actions = {
  enter = {
    label = MAC and not M.opts.paste and "copy" or "paste",
    run = function(item)
      run(item, "paste")
    end,
  },
  ["ctrl-y"] = {
    label = "copy",
    run = function(item)
      run(item, "copy")
    end,
  },
  ["ctrl-o"] = {
    label = "open",
    run = function(item)
      if not item then
        return
      end
      if MAC then
        open_item(item)
      elseif item.index ~= nil then
        flick.spawn({ "omarchy-clipboard-open", "--history-index", tostring(item.index) })
      end
    end,
  },
}

if MAC then
  M.actions["ctrl-d"] = {
    label = "forget",
    run = function(item, ctx)
      if item then
        flick_clip("delete", item)
        ctx:refresh()
      end
    end,
  }
end

function M.preview(item)
  local meta = { { "type", item.kind } }
  if item.when then
    meta[#meta + 1] = { "copied", item.when }
  end
  if item.kind == "image" then
    return { image = item.path, title = item.title, meta = meta }
  end
  if item.image then
    meta[#meta + 1] = { "file", item.image }
    return { image = item.image, title = item.title, meta = meta }
  end
  if item.files then
    return { title = item.title, text = table.concat(item.files, "\n"), mono = true, meta = meta }
  end
  return { title = item.title, text = item.text, mono = true }
end

--- Register the picker. `spec` overrides any field (hotkey, window, theme...).
function M.setup(spec)
  M.actions.enter.label = (MAC and not M.opts.paste) and "copy" or "paste"
  local picker = {
    prompt = "",
    placeholder = " Clipboard…",
    items = M.items,
    actions = M.actions,
    preview = M.preview,
  }
  for k, v in pairs(spec or {}) do
    picker[k] = v
  end
  flick.picker("clip", picker)
end

return M
