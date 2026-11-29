-- Look and feel. Returned as a table and passed to flick.setup{ theme = ... }
-- in init.lua; pickers can also take a modified copy as their own `theme`.

return {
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
	error = "#ff6c60",

	font = "CaskaydiaCove Nerd Font Propo",
	mono_font = "CaskaydiaCove Nerd Font",
	font_size = 14,
	input_font_size = 19,

	row_height = 46, -- below ~36 suits subtitle = "inline"
	subtitle = "below", -- "below" | "inline" | "hidden"
	icon_size = 18,
	radius = 14,
	border_width = 1,
	padding = 12,
	blur = true,
	cursor = "bar", -- "bar" | "block" | "underline"
}
