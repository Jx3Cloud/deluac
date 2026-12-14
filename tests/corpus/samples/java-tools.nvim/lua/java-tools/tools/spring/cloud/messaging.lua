---@mod java-tools.tools.spring.cloud.messaging topics and queues across services
---
---@brief [[
---Who sends to and who listens on each topic, queue and destination in the workspace:
---
---  Kafka         @KafkaListener(topics)        kafkaTemplate.send("topic", ...)
---  RabbitMQ      @RabbitListener(queues)       rabbitTemplate.convertAndSend(exchange, key, ...)
---  JMS           @JmsListener(destination)     jmsTemplate.convertAndSend("queue", ...)
---  Cloud Stream  spring.cloud.stream.bindings.<fn>-in-0 / -out-0 destinations,
---                and streamBridge.send("binding", ...)
---
---Files are read once and again only when they change.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local strings = require('java-tools.tools.spring.cloud.strings')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.cloud.Message
---@field topic string
---@field role 'producer'|'consumer'
---@field kind 'kafka'|'rabbit'|'jms'|'stream'
---@field service java-tools.cloud.Service
---@field path string
---@field row integer
---@field col integer
---@field label string What to show, like `OrderEvents.publish`.

local LISTENERS = {
  KafkaListener = { kind = 'kafka', keys = { 'topics', 'value' } },
  RabbitListener = { kind = 'rabbit', keys = { 'queues', 'value' } },
  JmsListener = { kind = 'jms', keys = { 'destination' } },
}

---The kind of a send call, from what it is called on and what the file imports.
---@param name string
---@param receiver string|nil
---@param text string
---@return string|nil
local function send_kind(name, receiver, text)
  local r = (receiver or ''):lower()

  if
    (name == 'send' or name == 'sendDefault') and (r:find('kafka') or text:find('org.springframework.kafka', 1, true))
  then
    return 'kafka'
  end

  if name == 'send' and r:find('bridge') then
    return 'stream'
  end

  if name == 'convertAndSend' or name == 'convertSendAndReceive' or name == 'send' then
    if r:find('rabbit') or r:find('amqp') then
      return 'rabbit'
    elseif r:find('jms') then
      return 'jms'
    end
  end
end

---@param path string
---@return any
local function stamp_of(path)
  local buf = vim.fn.bufnr(path)

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    return 'b' .. vim.api.nvim_buf_get_changedtick(buf)
  end

  return util.mtime(path)
end

local file_cache = {} ---@type table<string, { stamp: any, sends: table[], listens: table[] }>

---Sends and listens declared in one file, positions included.
---@param path string
---@param file java-tools.java.File
---@return { sends: table[], listens: table[] }
local function scan_file(path, file)
  local stamp = stamp_of(path)
  local hit = file_cache[path]

  if hit and hit.stamp == stamp then
    return hit
  end

  local text = util.file_text(path) or ''
  local starts = scanner.line_starts(text)
  local out = { stamp = stamp, sends = {}, listens = {} }

  for _, t in ipairs(file.all_types) do
    local holders = { { anns = t.annotations, label = t.name } }

    for _, m in ipairs(t.methods) do
      table.insert(holders, { anns = m.annotations, label = t.name .. '.' .. m.name })
    end

    for _, h in ipairs(holders) do
      for _, a in ipairs(h.anns) do
        local spec = LISTENERS[a.name]

        if spec then
          for _, key in ipairs(spec.keys) do
            for _, topic in ipairs(scanner.arg_strings(a, key)) do
              table.insert(out.listens, { topic = topic, kind = spec.kind, row = a.row, col = a.col, label = h.label })
            end
          end
        end
      end
    end
  end

  -- Calls live in method bodies, which the declaration scanner skips.
  if text:find('send', 1, true) or text:find('Send', 1, true) then
    local toks = scanner.tokenize(text)

    for i, tok in ipairs(toks) do
      if tok.t == 'string' then
        local name, receiver, arg = strings.call_around(toks, i)
        local kind = name and send_kind(name, receiver, text)

        if kind then
          local row, col = scanner.rc(starts, tok.s)
          local nxt = toks[i + 2]
          local two_strings = arg == 1 and toks[i + 1] and toks[i + 1].v == ',' and nxt and nxt.t == 'string'

          -- convertAndSend(exchange, routingKey, ...) goes to the routing key's queue.
          if kind == 'rabbit' and two_strings then
            table.insert(out.sends, { topic = nxt.v, exchange = tok.v, kind = kind, row = row, col = col })
          elseif arg == 1 then
            table.insert(out.sends, { topic = tok.v, kind = kind, row = row, col = col, receiver = receiver })
          end
        end
      end
    end
  end

  file_cache[path] = out

  return out
end

---Cloud Stream bindings of a service's config: `<fn>-in-0` consumes, `<fn>-out-0` produces.
---@param svc java-tools.cloud.Service
---@return { fn: string, role: string, topic: string, binding: string }[]
local function stream_bindings(svc)
  local out = {}

  for key, value in pairs(svc.props) do
    local binding = key:match('^spring%.cloud%.stream%.bindings%.([^.]+)%.destination$')

    if binding then
      local fn, dir = binding:match('^(.-)%-(%a+)%-%d+$')

      for topic in value:gmatch('[^,%s]+') do
        table.insert(out, {
          fn = fn or binding,
          role = dir == 'in' and 'consumer' or 'producer',
          topic = topic,
          binding = binding,
        })
      end
    end
  end

  return out
end

---Where a config key sits in a service's config files, for locations.
---@param svc java-tools.cloud.Service
---@param needle string
---@return string|nil path, integer row
local function config_location(svc, needle)
  for _, name in ipairs { 'application.yml', 'application.yaml', 'application.properties' } do
    local path = vim.fs.joinpath(svc.resources, name)
    local text = util.read_file(path)

    if text then
      local row = 0

      for line in (text .. '\n'):gmatch('(.-)\n') do
        if line:find(needle, 1, true) then
          return path, row
        end

        row = row + 1
      end
    end
  end

  return nil, 0
end

---Every message endpoint of the workspace.
---@param ws java-tools.cloud.Workspace
---@return java-tools.cloud.Message[]
function M.all(ws)
  local index = require('java-tools.java.index')
  local out = {}

  for _, svc in ipairs(ws.services) do
    if index.is_built(svc.root) then
      local seen = {}

      for _, list in pairs(index.model(svc.root).types) do
        for _, entry in ipairs(list) do
          if not seen[entry.path] and vim.startswith(entry.path, svc.dir .. '/') then
            seen[entry.path] = true
            local found = scan_file(entry.path, entry.file)

            for _, l in ipairs(found.listens) do
              table.insert(out, vim.tbl_extend('force', l, { role = 'consumer', service = svc, path = entry.path }))
            end

            for _, s in ipairs(found.sends) do
              local topic = s.topic

              -- streamBridge.send names a binding, whose destination is the topic.
              if s.kind == 'stream' then
                topic = svc.props['spring.cloud.stream.bindings.' .. topic .. '.destination'] or topic
              end

              table.insert(out, {
                topic = topic,
                role = 'producer',
                kind = s.kind,
                service = svc,
                path = entry.path,
                row = s.row,
                col = s.col,
                label = (s.receiver or s.kind) .. '.send',
              })
            end
          end
        end
      end

      for _, b in ipairs(stream_bindings(svc)) do
        local path, row = config_location(svc, b.binding)

        if path then
          table.insert(out, {
            topic = b.topic,
            role = b.role,
            kind = 'stream',
            service = svc,
            path = path,
            row = row,
            col = 0,
            label = b.fn,
          })
        end
      end
    else
      index.get(svc.root)
    end
  end

  return out
end

---Messages grouped by topic.
---@param ws java-tools.cloud.Workspace
---@return table<string, { producers: java-tools.cloud.Message[], consumers: java-tools.cloud.Message[] }>
function M.topics(ws)
  local out = {}

  for _, msg in ipairs(M.all(ws)) do
    out[msg.topic] = out[msg.topic] or { producers = {}, consumers = {} }
    table.insert(msg.role == 'producer' and out[msg.topic].producers or out[msg.topic].consumers, msg)
  end

  return out
end

---Whether a string under the cursor names a topic, and the role of that place.
---@param ctx java-tools.server.Ctx
---@return { topic: string, role: string, token: java-tools.java.Token }|nil
function M.at(ctx)
  local a = strings.annotation_at(ctx)

  if a and LISTENERS[a.ann.name] then
    return { topic = a.token.v, role = 'consumer', token = a.token }
  end

  local c = strings.call_at(ctx)

  if c and c.arg <= 2 and send_kind(c.name, c.receiver, ctx.text) then
    return { topic = c.token.v, role = 'producer', token = c.token }
  end
end

return M
