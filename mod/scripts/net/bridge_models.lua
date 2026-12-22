-- The app's models: the list the owner's window shows, choosing and switching (/ai model, the window's picker), the models and model ops.
local util = require("scripts.core.util")
local naming = require("scripts.core.names")
local catalog = require("scripts.net.catalog")
local gui = require("scripts.ui.gui")
local roster = require("scripts.crew.roster")
local link = require("scripts.net.bridge_app")
local owner_of = link.owner_of
local scoped = link.scoped
local app_of = link.app_of
local ops = link.ops
local M = {}

-- The app's models (protocol 8), by app id: storage.models[app] = {catalog = {{name, label, provider, provider_label, model, model_label}}, default, pending,
-- request = {id, name}}. `catalog` and `default` (the model new engineers start with, and those with none of their own) are what the
-- app published (public names and labels only); `request` is the owner's choice of a new default, returned by roster until the app
-- acknowledges its id; `pending` is the app's own switch of it in progress. Each engineer has its own model in `rec.model` =
-- {active, pending, request = {id, name}} (`active`: what its host confirmed, nil meaning the default; `request`: the owner's choice
-- until the host acknowledges its id with the `model` op). Dropped when the app is paired again or its owner is removed.
local app_owns = util.owns_app
local MAX_MODELS = 200
local MAX_MODEL_NAME = 64
local MAX_MODEL_LABEL = 120

-- What the owner's chat window shows of the app's models (gui.lua): names and labels as published, the
-- active one and the one being switched to (the owner's request until the app takes it, then the app's own).
local function models_view(owner, id)
  local app = app_of(owner)
  local m = app and (storage.models or {})[app]
  if not (m and m.catalog) then return nil end
  -- (Of engineer `id` when one is named: its own model, else the default; else the default's.)
  local rec = id and storage.engineers[id]
  local own = rec and rec.owner == owner and (rec.model or {}) or nil
  -- Entries in the app's order; providers in order of first appearance (a model's provider is "models" when the app named none).
  local names, labels, providers, by_provider = {}, {}, {}, {}
  for i, entry in ipairs(m.catalog) do
    names[i], labels[i] = entry.name, entry.label
    local id = entry.provider or "models"
    if not by_provider[id] then
      by_provider[id] = {id = id, label = entry.provider_label or "Models", entries = {}}
      providers[#providers + 1] = by_provider[id]
    end
    local list = by_provider[id].entries
    list[#list + 1] = {name = entry.name, label = entry.label, model = entry.model or entry.name, model_label = entry.model_label or entry.label}
  end
  if own then
    return {names = names, labels = labels, providers = providers, active = own.active or m.default,
      pending = own.request and own.request.name or own.pending}
  end
  return {names = names, labels = labels, providers = providers, active = m.default, pending = m.request and m.request.name or m.pending}
end
gui.models_of = models_view

-- A string from the app or a player, safe to show: no rich text brackets or control characters, cut to `max`.
local function plain(text, max)
  return naming.cut(naming.clean(text, true), max)
end

-- The label of a model by its name in `view`.
local function label_of(view, name)
  for i, n in ipairs(view.names) do if n == name then return view.labels[i] end end
  return name
end

-- Records the owner's request for `chosen` (an offered name). `scope`: {kind = "engineer", id}: that engineer's model;
-- {kind = "default"}: the model new engineers (and those with none of their own) start with; {kind = "all"}: every engineer of
-- the owner. One request per target, the newer replaces the older; each is returned by roster until the app acknowledges its id.
local function request_model(index, m, view, chosen, scope)
  local label = label_of(view, chosen)
  local function next_id()
    storage.model_seq = (storage.model_seq or 0) + 1
    return storage.model_seq
  end
  if scope.kind == "default" then
    if chosen == m.default and not view.pending then return "Already the default model: " .. label .. "." end
    m.request = {id = next_id(), name = chosen}
    gui.show_models(index)
    return "The default model for new engineers will be " .. label .. " (the engineers keep their own)."
  end
  if scope.kind == "all" then
    local count = 0
    for _, id in ipairs(util.engineer_ids(index)) do
      local rec = storage.engineers[id]
      rec.model = rec.model or {}
      if (rec.model.active or m.default) ~= chosen or rec.model.request or rec.model.pending then
        rec.model.request = {id = next_id(), name = chosen}
        count = count + 1
      end
    end
    gui.show_models(index)
    if count == 0 then return "Every engineer already uses " .. label .. "." end
    return "Switching " .. count .. " engineer" .. (count == 1 and "" or "s") .. " to " .. label .. " once their current turns end."
  end
  local rec = storage.engineers[scope.id]
  if not (rec and rec.owner == index) then return "You have no engineer to choose a model for." end
  rec.model = rec.model or {}
  local current = rec.model.active or m.default
  local pending = rec.model.request and rec.model.request.name or rec.model.pending
  if chosen == current and not pending then return (rec.name or "Engineer") .. " already uses " .. label .. "." end
  rec.model.request = {id = next_id(), name = chosen}
  gui.show_models(index)
  return (rec.name or "Engineer") .. ": switching to " .. label .. " once its current turn ends."
end

-- `/ai model [default | all] [provider [model] | name]` and the chat window's lists: the one place an owner chooses models.
-- `index` is the player asking (only the owner of a paired app may); `id` the engineer it is for (an own one: the selected one
-- by default). Without `text` it lists the models grouped by provider, marking that engineer's; a model's own name still works;
-- `<provider>` alone lists that provider's models (or chooses its only one). `default` sets the model new engineers start with,
-- `all` every engineer of the owner. Choosing records one request per target (a newer one replaces it), which roster hands to the
-- app until it acknowledges the id; nothing goes into the chat or the AI's events. Returns the answer for that player.
function M.choose_model(index, text, id)
  if not app_owns(index) then
    return "Only the owner of a paired AI Engineer app can choose its model."
  end
  local app = app_of(index)
  local m = (storage.models or {})[app]
  if not (m and m.catalog) then
    return "The AI Engineer app hasn't sent its list of models yet."
  end
  local scope = {kind = "engineer", id = id or util.owned_selected(index)}
  local rest = plain(text, MAX_MODEL_NAME * 2)
  local first, tail = rest:match("^(%S+)%s+(.+)$")
  if first and (first:lower() == "default" or first:lower() == "all") then
    scope = {kind = first:lower()}
    text = tail
  end
  -- (An owner without an engineer yet chooses the default: the model the first one starts with.)
  if scope.kind == "engineer" and not scope.id then scope = {kind = "default"} end
  local view = models_view(index, scope.kind == "engineer" and scope.id or nil)
  local words = {}
  for w in plain(text, MAX_MODEL_NAME * 2):lower():gmatch("%S+") do words[#words + 1] = w end
  local function mark(n)
    return n == view.active and " (active)" or n == view.pending and " (switching to it)" or ""
  end
  local function list_provider(lines, provider)
    for _, e in ipairs(provider.entries) do
      lines[#lines + 1] = "  " .. e.model .. ": " .. e.model_label .. mark(e.name)
    end
  end
  if #words == 0 then
    local rec = scope.kind == "engineer" and storage.engineers[scope.id] or nil
    local lines = {"Models" .. (rec and (" for " .. (rec.name or "Engineer")) or "") .. " (choose with /ai model <provider> <model>; /ai model default ... for new engineers, /ai model all ... for every one):"}
    for _, provider in ipairs(view.providers) do
      lines[#lines + 1] = provider.label .. " (" .. provider.id .. ")"
      list_provider(lines, provider)
    end
    return table.concat(lines, "\n")
  end
  -- A model's own name (as before), else a provider and, optionally, one of its models.
  -- (A provider's id wins over a model of the same name: the coding CLIs' default profiles are named like them.)
  local chosen
  local provider
  for _, p in ipairs(view.providers) do
    if p.id:lower() == words[1] or p.label:lower() == words[1] then provider = p end
  end
  if #words == 1 and not provider then
    for _, n in ipairs(view.names) do if n:lower() == words[1] then chosen = n end end
  end
  if not chosen then
    if not provider then
      local ids = {}
      for _, p in ipairs(view.providers) do ids[#ids + 1] = p.id end
      return "There's no provider or model called \"" .. words[1] .. "\". Choose a provider: " .. table.concat(ids, ", ") .. "."
    end
    if #words == 1 then
      if #provider.entries ~= 1 then
        local lines = {provider.label .. " models (choose with /ai model " .. provider.id .. " <model>):"}
        list_provider(lines, provider)
        return table.concat(lines, "\n")
      end
      chosen = provider.entries[1].name
    else
      local want = table.concat(words, " ", 2)
      for _, e in ipairs(provider.entries) do
        if e.model:lower() == want or e.model_label:lower() == want or e.name:lower() == want then chosen = e.name end
      end
      if not chosen then
        local ids = {}
        for _, e in ipairs(provider.entries) do ids[#ids + 1] = e.model end
        return provider.label .. " has no model called \"" .. want .. "\". Its models: " .. table.concat(ids, ", ") .. "."
      end
    end
  end
  return request_model(index, m, view, chosen, scope)
end

-- A model picked in the owner's window, by the exact name its row stood for (no words parsed: a model named like its provider,
-- `codex`, is chosen, not listed), for the engineer `id` the window displays (an own one: rechecked here). Only the owner of a
-- paired app may; a name the app doesn't offer is refused.
function M.pick_model(index, name, id)
  if not app_owns(index) then
    return "Only the owner of a paired AI Engineer app can choose its model."
  end
  local m = (storage.models or {})[app_of(index)]
  local rec = id and storage.engineers[id]
  if id and not (rec and rec.owner == index) then return "Only an engineer's owner can choose its model." end
  local view = m and m.catalog and models_view(index, id)
  if not view then
    return "The AI Engineer app hasn't sent its list of models yet."
  end
  for _, n in ipairs(view.names) do
    if n == name then return request_model(index, m, view, name, id and {kind = "engineer", id = id} or {kind = "default"}) end
  end
  return "There's no model called \"" .. plain(name, MAX_MODEL_NAME) .. "\" in the app's list anymore."
end

-- `/ai model [name]` typed, or a model picked in the window's list (by its name, for the engineer `id` the window shows): the
-- answer goes to this player's own window (not stored, nobody else sees it), else their game chat. The window shows the active
-- model again (a refused or unknown choice doesn't stay selected). A typed one is for the selected engineer, who must be the
-- player's own: another's (assigned to them) is its owner's to set.
function M.model_said(player, name, exact, id)
  local answer
  if exact then
    answer = M.pick_model(player.index, name, id)
  else
    local sel, own = roster.selected(player)
    local words = tostring(name):match("^%s*(%S+)")
    local general = words and (words:lower() == "default" or words:lower() == "all") and tostring(name):match("^%s*%S+%s+%S")
    if sel and not own and not general then
      answer = "Only " .. (util.find_player(storage.engineers[sel].owner) or {name = "its owner"}).name .. " can choose the model of " .. roster.label(storage.engineers[sel]) .. "."
    else
      answer = M.choose_model(player.index, name, own and sel or nil)
    end
  end
  if not gui.show_here(player, "AI Engineer", answer) then player.print(answer) end
  gui.show_models(player.index)
end

-- Saves from before models belonged to engineers (protocol 6/7) kept the app's active model as `active`: it is the app's default now,
-- the model every engineer without a model of its own runs on, so nothing changes on upgrade (a request pending then is the default's).
function M.migrate_models()
  for _, m in pairs(storage.models or {}) do
    if m.default == nil then m.default = m.active end
    m.active = nil
  end
end

-- The app's models (protocol 6): `catalog` ({name, label, provider, provider_label, model, model_label} each: public names and labels only, no addresses),
-- the app's `default` model name and its own `pending` switch of it, published after pairing or a reconnect and when
-- they change; `ack` acknowledges the default request roster returned (by id), which then stops being returned.
-- (An engineer's own model is the `model` op below.)
ops.models = function(req)
  local owner = owner_of(req.app)
  if not owner then util.fail("Not paired") end
  -- The whole payload is checked before anything is kept: a malformed one changes nothing (the request stays).
  local list = req.catalog
  if type(list) ~= "table" or #list > MAX_MODELS then util.fail("Bad model list") end
  local count = 0
  for _ in pairs(list) do count = count + 1 end
  if count ~= #list then util.fail("Bad model list") end -- an array, nothing else
  local models, known = {}, {}
  for i, entry in ipairs(list) do
    if type(entry) ~= "table" then util.fail("Bad model entry") end
    local name, label = entry.name, entry.label
    if type(name) ~= "string" or #name > MAX_MODEL_NAME or not name:match("^[%w%._%-]+$") or known[name] then
      util.fail("Bad model name")
    end
    -- (A long one is trimmed below, never refused: the app counts it in other units than these bytes, and the list would be lost.)
    if type(label) ~= "string" or label == "" then util.fail("Bad model label") end
    known[name] = true
    label = plain(label, MAX_MODEL_LABEL)
    -- The grouping (protocol 6): a provider's id and label, the model's short id and label; all optional text, shown plain.
    local provider = entry.provider
    if provider ~= nil and not (type(provider) == "string" and #provider <= MAX_MODEL_NAME and provider:match("^[%w%._%-]+$")) then
      util.fail("Bad model provider")
    end
    local function text(v, max, fallback)
      if type(v) ~= "string" then return fallback end
      v = plain(v, max)
      return v ~= "" and v or fallback
    end
    local model = text(entry.model, 80, name)
    if not model:match("^[%w%._%-%+:/ ]+$") then model = name end
    models[i] = {name = name, label = label ~= "" and label or name, provider = provider,
      provider_label = provider and text(entry.provider_label, 60, provider) or nil,
      model = provider and model or nil, model_label = provider and text(entry.model_label, 80, label ~= "" and label or name) or nil}
  end
  -- `default` and `pending`: a listed name, or left out.
  for _, key in ipairs({"default", "pending"}) do
    if req[key] ~= nil and not (type(req[key]) == "string" and known[req[key]]) then util.fail("Bad " .. key .. " model") end
  end
  if req.ack ~= nil and type(req.ack) ~= "number" then util.fail("Bad acknowledgement") end
  local default, pending = req.default, req.pending
  storage.models = storage.models or {}
  local m = storage.models[req.app] or {}
  storage.models[req.app] = m
  m.catalog, m.default, m.pending = models, default, pending
  -- Taken: the app says so. (A request for a model the list doesn't hold stays: the app may only not have found it yet, and it
  -- acknowledges or refuses every request itself.)
  if m.request and m.request.id == req.ack then m.request = nil end
  gui.show_models(owner)
  return {}
end

-- An engineer's own model (protocol 8, engineer scope): `active` the name its host runs it on (nil: the app's default), `pending` its
-- own switch in progress, `ack` the id of the request roster returned for it (which then stops being returned), `error` why a switch
-- didn't happen (said in its chat; the request is dropped).
ops.model = function(req)
  local id, owner = scoped(req)
  if not owner then util.fail("Not paired") end
  local rec = storage.engineers[id]
  local m = (storage.models or {})[req.app]
  local known = {}
  for _, entry in ipairs(m and m.catalog or {}) do known[entry.name] = true end
  for _, key in ipairs({"active", "pending"}) do
    local v = req[key]
    if v ~= nil and not (type(v) == "string" and #v <= MAX_MODEL_NAME and v:match("^[%w%._%-]+$")) then util.fail("Bad " .. key .. " model") end
  end
  if req.pending ~= nil and not known[req.pending] then util.fail("Bad pending model") end
  if req.ack ~= nil and type(req.ack) ~= "number" then util.fail("Bad acknowledgement") end
  if req.error ~= nil and type(req.error) ~= "string" then util.fail("Bad error") end
  rec.model = rec.model or {}
  rec.model.active, rec.model.pending = req.active, req.pending
  -- (`unavailable`: `active` is a model its host can't make now and waits for the owner to choose another.)
  rec.model.unavailable = req.unavailable == true or nil
  local request = rec.model.request
  -- Done or refused: the app says so (the request stays until it does, so a reconnect finds it again).
  if request and request.id == req.ack then rec.model.request = nil end
  if req.error and req.error ~= "" then gui.log(id, "AI Engineer", plain(req.error, 300)) end
  gui.show_models(owner)
  return {}
end

return M
