-- Web picker: Chrome bookmarks, history (type "h:"), open tabs (with remote
-- debugging on), and search-engine rows for whatever you typed.
-- A port of ~/.local/bin/browser-search.

local M = {}

local linux = flick.os == "linux"

M.opts = {
	-- macOS: an app name for `open -a`. Linux: a command, run with the url.
	app = linux and "chromium" or "Google Chrome",
	profile = linux and (flick.home .. "/.config/chromium/Default")
		or (flick.home .. "/Library/Application Support/Google/Chrome/Default"),
	search = "https://duckduckgo.com/?q=%s",
	-- Rows offered for the typed query. The bang is appended to the query and
	-- sent through `search` (so DuckDuckGo does the redirect).
	engines = {
		{ name = "Google", bang = "!g", icon = "\u{f1a0}" },
		{ name = "DuckDuckGo", bang = "", icon = "\u{f002}" },
		{ name = "Wikipedia", bang = "!w", icon = "\u{f266}" },
	},
	-- Bookmarks (by name) that open in Chrome app mode: own window, no tabs.
	app_mode = { ["Spotify"] = true },
	-- browser-search-shots writes sha1(url).png here; shown in the preview.
	shots = flick.home .. "/.cache/browser-search/shots",
	favicons = flick.cache_dir .. "/favicons",
	history_limit = 3000,
	-- Chrome must run with --remote-debugging-port for open tabs to show.
	debug_port = 9222,
	open_tabs = false,
}

local o = M.opts
local GLOBE = "\u{f0ac}" -- nerd-font globe, for pages without a favicon

local function search_url(q)
	local encoded = flick.url_encode(q)
	return (o.search:gsub("%%s", function()
		return encoded
	end))
end

local function favicon_path(url)
	return o.favicons .. "/" .. flick.sha1(url) .. ".png"
end

-- Pull favicons for these urls out of Chrome's Favicons DB into PNG files.
-- Runs once per config load for urls we haven't cached yet.
local done = {}
local function extract_favicons(urls)
	local missing = {}
	for _, u in ipairs(urls) do
		if not done[u] and not flick.exists(favicon_path(u)) then
			missing[#missing + 1] = u
		end
		done[u] = true
	end
	if #missing == 0 then
		return
	end
	local marks = string.rep("?,", #missing):sub(1, -2)
	local ok, rows = pcall(flick.sqlite, o.profile .. "/Favicons", [[
    SELECT m.page_url AS url, b.image_data AS png, b.width AS w
    FROM icon_mapping m JOIN favicon_bitmaps b ON b.icon_id = m.icon_id
    WHERE m.page_url IN (]] .. marks .. [[) AND b.width <= 32
    ORDER BY b.width ASC]], missing)
	if not ok then
		print("favicons: " .. tostring(rows))
		return
	end
	-- Largest bitmap <= 32px wins (rows are ordered by width).
	local best = {}
	for _, r in ipairs(rows) do
		best[r.url] = r.png
	end
	for url, png in pairs(best) do
		flick.write_file(favicon_path(url), png)
	end
end

local function icon_for(url, fallback)
	local p = favicon_path(url)
	if flick.exists(p) then
		return p
	end
	return fallback
end

function M.bookmarks()
	local data = flick.json.read(o.profile .. "/Bookmarks")
	if not data then
		return {}
	end

	local items, urls = {}, {}
	local function visit(node, folder, depth)
		if node.type == "url" then
			urls[#urls + 1] = node.url
			items[#items + 1] = {
				title = node.name ~= "" and node.name or node.url,
				subtitle = node.url,
				url = node.url,
				kind = "bookmark",
				badge = folder,
			}
		elseif node.children then
			-- Roots ("Bookmarks bar", "Other") aren't worth a badge; real folders are.
			local sub = depth > 0 and node.name or nil
			for _, child in ipairs(node.children) do
				visit(child, sub, depth + 1)
			end
		end
	end
	for _, root in ipairs({ "bookmark_bar", "other", "synced" }) do
		if data.roots[root] then
			visit(data.roots[root], nil, 0)
		end
	end

	extract_favicons(urls)
	for _, it in ipairs(items) do
		it.icon = icon_for(it.url, GLOBE)
	end
	return items
end

function M.history()
	local ok, rows = pcall(
		flick.sqlite,
		o.profile .. "/History",
		[[
    SELECT url, title, max(last_visit_time) AS t
    FROM urls
    WHERE hidden = 0
      AND url NOT LIKE 'chrome://%'
      AND url NOT LIKE 'chrome-extension://%'
    GROUP BY coalesce(nullif(title, ''), url)
    ORDER BY t DESC
    LIMIT ?]],
		{ o.history_limit }
	)
	if not ok then
		print("history: " .. tostring(rows))
		return {}
	end
	local items = {}
	for i, r in ipairs(rows) do
		local title = (r.title and r.title ~= "") and r.title or r.url
		items[i] = {
			title = title,
			subtitle = r.url,
			url = r.url,
			kind = "history",
			icon = icon_for(r.url, GLOBE),
		}
	end
	return items
end

function M.tabs()
	if not o.open_tabs then
		return {}
	end
	local body = flick.http.get(("http://127.0.0.1:%d/json/list"):format(o.debug_port), { timeout = 0.3 })
	if not body then
		return {}
	end
	local items = {}
	for _, t in ipairs(flick.json.decode(body) or {}) do
		if t.type == "page" and t.url ~= "" then
			items[#items + 1] = {
				title = t.title ~= "" and t.title or t.url,
				subtitle = t.url,
				url = t.url,
				tab_id = t.id,
				kind = "tab",
				badge = "open",
				icon = icon_for(t.url, GLOBE),
			}
		end
	end
	return items
end

local function looks_like_url(q)
	return q:match("^https?://") or q:match("^[%w%-]+%.[%a][%w%.%-]*[/:]?%S*$")
end

-- Extra rows for the typed text, shown under the fuzzy matches.
function M.query(q)
	q = flick.trim(q)
	if q == "" or q:match("^[Hh]:") then
		return {}
	end

	if looks_like_url(q) then
		local url = q:match("^https?://") and q or ("https://" .. q)
		return { { title = "Open " .. url, url = url, kind = "url", icon = "\u{f0c1}" } }
	end

	-- An explicit !bang: DuckDuckGo handles it, nothing else is relevant.
	if (" " .. q):match("%s!%S+") then
		return {
			exclusive = true,
			items = { { title = "Search: " .. q, query = q, kind = "search", icon = "\u{f002}" } },
		}
	end

	local rows = {}
	for _, e in ipairs(o.engines) do
		rows[#rows + 1] = {
			title = ("Search %s: %s"):format(e.name, q),
			query = e.bang ~= "" and (q .. " " .. e.bang) or q,
			kind = "search",
			icon = e.icon,
			-- Don't let the fuzzy highlighter light up "Search Google".
			match = q,
		}
	end
	return rows
end

-- What an item (or, with nothing selected, the raw query) should open.
local function target(item, ctx)
	if item == nil then
		local q = flick.trim(ctx.query):gsub("^[Hh]:%s*", "")
		if q == "" then
			return nil
		end
		if looks_like_url(q) then
			return q:match("^https?://") and q or ("https://" .. q)
		end
		return search_url(q)
	end
	if item.kind == "search" then
		return search_url(item.query)
	end
	return item.url
end

local function open(url, how)
	how = how or {}
	if how.app_mode then
		return flick.open("", { app = o.app, new = true, args = { "--app=" .. url } })
	end
	if how.new_window then
		return flick.open("", { app = o.app, new = true, args = { "--new-window", url } })
	end
	flick.open(url, { app = o.app })
end

local function close_active_tab()
	if linux then
		return -- no AppleScript; the new url just opens in a new tab
	end
	flick.osascript(([[
    tell application "%s"
      if (count of windows) > 0 then close active tab of front window
    end tell]]):format(o.app))
end

M.actions = {
	enter = {
		label = "open",
		run = function(item, ctx)
			local url = target(item, ctx)
			if not url then
				return ctx:keep_open()
			end
			if item and item.kind == "tab" and item.tab_id then
				flick.http.get(
					("http://127.0.0.1:%d/json/activate/%s"):format(o.debug_port, item.tab_id),
					{ timeout = 0.3 }
				)
				if not linux then
					flick.osascript(('tell application "%s" to activate'):format(o.app))
				end
				return
			end
			open(url, { app_mode = item and item.kind == "bookmark" and o.app_mode[item.title] })
		end,
	},
	["alt-enter"] = {
		label = "replace tab",
		run = function(item, ctx)
			local url = target(item, ctx)
			if not url then
				return
			end
			close_active_tab()
			open(url)
		end,
	},
	["ctrl-t"] = {
		label = "new window",
		run = function(item, ctx)
			local url = target(item, ctx)
			if url then
				open(url, { new_window = true })
			end
		end,
	},
	["ctrl-y"] = {
		label = "copy url",
		run = function(item, ctx)
			local url = target(item, ctx)
			if url then
				flick.clipboard.set(url)
			end
		end,
	},
}

function M.preview(item)
	if not item.url then
		return { title = item.title, text = "↵ to search" }
	end
	local meta = { { "kind", item.kind } }
	if item.badge and item.badge ~= "" then
		meta[#meta + 1] = { "folder", item.badge }
	end
	return {
		image = o.shots .. "/" .. flick.sha1(item.url) .. ".png",
		title = item.title,
		text = item.url,
		meta = meta,
	}
end

--- Register the picker. `spec` overrides any field (hotkey, window, theme...).
function M.setup(spec)
	local picker = {
		prompt = "",
		placeholder = "Bookmarks, h: history, or search the web…",
		sources = {
			{ name = "tabs", items = M.tabs },
			{ name = "bookmarks", items = M.bookmarks },
			{ name = "history", prefix = "h:", items = M.history, refresh = 60 },
		},
		query = M.query,
		actions = M.actions,
		preview = M.preview,
	}
	for k, v in pairs(spec or {}) do
		picker[k] = v
	end
	flick.picker("web", picker)
end

return M
