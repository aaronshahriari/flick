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
		-- Fit the height to this many result rows (the rest scroll). Or set a
		-- fixed `height = 560` instead; a picker's own height/max_rows wins.
		max_rows = 5,
		-- "center" | "top" | "bottom" | "top-left" ... or { x = 0.5, y = 0.25 },
		-- fractions of the free space (0 = left/top edge, 1 = right/bottom).
		position = "top",
		offset = { x = 0, y = 0 }, -- nudge in px after positioning
		screen = "mouse", -- "mouse" | "main"
	},

	preview = { width = 0.42, visible = false },

	-- Defaults are plain macOS: arrows, page up/down, cmd-up/down, escape.
	-- Built-ins: down up page_down page_up first last close
	-- toggle_preview clear reload noop.
	-- Karabiner turns physical Ctrl into Cmd outside terminals, and flick never
	-- becomes the frontmost app, so the same keypress arrives as ctrl-n or
	-- cmd-n depending on what's behind the popup. Bind both.
	keys = {
		["cmd-n"] = "down",
		["cmd-p"] = "up",
	},

	footer = true, -- key-hint bar at the bottom
	wrap = false, -- down on the last row stays there (true: jumps to the top)

	-- Per-picker overrides. Anything here wins over the globals above.
	-- Keys: hotkey, preview, footer, wrap, window, theme, prompt, placeholder.
	pickers = {
		web = {
			hotkey = "hyper+g",
			preview = false,
		},
	},
})

local web = require("web")
web.opts.open_tabs = false -- needs Chrome running with --remote-debugging-port
web.setup()
