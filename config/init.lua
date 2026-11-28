-- flick config. Saved changes reload automatically; errors show in the popup
-- and in ~/.cache/flick/flick.log.
--
--   init.lua    global options + which pickers to load (this file)
--   theme.lua   colours, fonts, sizes
--   lua/*.lua   one module per picker (require "web")

flick.setup({
	theme = require("theme"),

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

	-- Defaults are plain macOS: arrows, page up/down, cmd-up/down, escape.
	-- Built-ins: down up page_down page_up first last close
	-- toggle_preview clear reload noop.
	keys = {
		["ctrl-n"] = "down",
		["ctrl-p"] = "up",
	},

	footer = true,
})

local web = require("web")
web.opts.open_tabs = false -- needs Chrome running with --remote-debugging-port
web.setup({
	hotkey = "hyper+g",
})
