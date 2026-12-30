-- Pickers that show every part of the panel, with made-up rows. For trying a build: see
-- scripts/try.sh (Linux) and scripts/test-macos.sh.
flick.setup {
  theme = { mono_font = flick.os == "macos" and "Menlo" or nil, background = "#1a1b26e0" },
  window = { width = 900, max_rows = 8, position = "center" },
  preview = { width = 0.45 },
}

local names = {
  "Blood language guide", "Hyprland wiki", "Lua 5.4 reference manual", "Wayland layer shell protocol",
  "Weather in New York", "日本語のページ", "🔥 Emoji title ★", "Café naïve – “quotes”",
}
local items = {}
for i = 1, 5000 do
  local n = names[(i - 1) % #names + 1]
  items[i] = {
    title = i <= #names and n or n .. " " .. i, subtitle = "https://example.com/page/" .. i,
    badge = i % 3 == 0 and "bookmark" or nil, icon = i % 2 == 0 and "★" or flick.config_dir .. "/icon.png",
  }
end
local markdown = [[
# Heading

Some **bold**, *italic* and `inline code` in a paragraph long enough to wrap onto a second line.

- one
- two
  - nested

> a quote

```lua
print("code")
```
]]

flick.picker("demo", {
  hotkey = "hyper+g", footer = true, items = items,
  preview = function(item) return { title = item.title, markdown = markdown, meta = { { "Kind", "demo" } } } end,
  actions = {
    enter = { label = "Open", run = function(item) flick.write_file("~/chosen", item.title) end },
    ["ctrl-o"] = { label = "Fail", run = function() error("this action always fails") end },
  },
})

flick.picker("chat", {
  footer = true, input = { mode = "compose", placeholder = "Reply…", max_lines = 4 },
  window = { width = 640, height = 420 },
  theme = { background = "#14141499", radius = 20, cursor = "block" },
  preview_window = { position = "above" },
  header = { title = "fix the build", subtitle = "~/projects/demo", badge = "pi" },
  preview = function() return { markdown = ("A paragraph of a reply that's long enough to wrap in the pane.\n\n"):rep(9) .. "**The end.**" } end,
  actions = { enter = { label = "Send", run = function(_, ctx) flick.write_file("~/sent", ctx.input) end } },
})
