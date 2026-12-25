-- Run with lua scripts/brigada/test-super-v.lua. No desktop or clipboard access.
local w = {class = "org.omarchy.brigada", pid = 123, tags = {"terminal*"}}
local keys, command, paste = {}, nil, nil
local env = {
  o = {
    bind = function() end,
    rebind = function(key, _, action) if key == "SUPER + V" then paste = action end end,
  },
  hl = {
    get_active_window = function() return w end,
    exec_cmd = function(cmd) command = cmd end,
    dsp = {send_key_state = function(event) return event end},
    dispatch = function(e) table.insert(keys, e.mods .. ":" .. e.key .. ":" .. e.state) end,
    timer = function(callback) callback() end,
  },
  ipairs = ipairs,
}
assert(loadfile("/usr/share/omarchy/default/hypr/bindings/clipboard.lua", "t", env))()
local file = assert(io.open(os.getenv("HOME") .. "/.config/hypr/bindings.lua"))
local code = file:read("*a")
file:close()
local start = assert(code:find("function o.herdr_paste", 1, true))
local stop = assert(code:find("\nend)", assert(code:find('o.rebind("SUPER + V"', start, true)), true))
assert(load(code:sub(start, stop + 4), "paste", "t", env))()
paste()
assert(command == "$HOME/.local/bin/herdr-universal-paste 123", "Brigada bypassed paste helper")
assert(#keys == 0)
env.o.herdr_paste(123, false)()
assert(table.concat(keys, ",") == "CTRL SHIFT:V:down,CTRL SHIFT:V:up")
keys = {}
env.o.herdr_paste(123, true)()
assert(table.concat(keys, ",") == "CTRL:V:down,CTRL:V:up")
keys = {}
w.pid = 456
env.o.herdr_paste(123, true)()
assert(#keys == 0)
print("Brigada Super+V text, image and focus checks passed")
