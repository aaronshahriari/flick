-- flick config. Saved changes reload automatically; errors show in the popup
-- and in ~/.cache/flick/flick.log. Modules live in ./lua (require "web").

flick.setup {
  theme = {
    -- "#rrggbb" or "#rrggbbaa". Translucent backgrounds get a native blur.
    background = "#141414e0",
    foreground = "#d4d4d4",
    muted = "#7c7c7c",
    accent = "#96cbfe",
    selection = "#ffffff14",
    selection_foreground = "#ffffff",
    border = "#ffffff1a",
    match = "#ffffb6",
    preview_background = "#00000033",
    font = "CaskaydiaCove Nerd Font Propo",
    mono_font = "CaskaydiaCove Nerd Font",
    font_size = 14,
    input_font_size = 19,
    row_height = 46,   -- below ~36 suits subtitle = "inline"
    subtitle = "below", -- "below" | "inline" | "hidden"
    radius = 14,
    blur = true,
  },

  window = {
    width = 980,
    height = 560,
    -- "center" | "top" | "bottom" | "top-left" ... or { x = 0.5, y = 0.25 },
    -- fractions of the free space (0 = left/top edge, 1 = right/bottom).
    position = "top",
    offset = { x = 0, y = 0 }, -- nudge in px after positioning
    screen = "mouse", -- "mouse" | "main"
  },

  preview = { width = 0.42, visible = true },

  -- Rebind built-ins: down up page_down page_up first last close
  -- toggle_preview clear reload noop.
  keys = {
    ["ctrl-j"] = "down",
    ["ctrl-k"] = "up",
  },

  footer = true,
}

local web = require("web")
web.opts.open_tabs = false -- needs Chrome running with --remote-debugging-port
web.setup {
  -- hyper+g is still bound in Hammerspoon to the old fzf flow; swap this to
  -- "hyper+g" once that binding is removed. Or call `flick toggle web` from
  -- Hammerspoon/skhd instead of using a hotkey here at all.
  hotkey = "hyper+shift+g",
}
