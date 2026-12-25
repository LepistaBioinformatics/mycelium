-- Atomic GCRA over every lock of one decision (see RateLimitStore::consume).
--
-- KEYS[i]           : key of lock i (all share one {tag}: one cluster slot)
-- ARGV[1]           : number of locks n
-- ARGV[2 + 4(i-1)]  : emission interval of lock i, in microseconds
-- ARGV[3 + 4(i-1)]  : cost of this request on lock i, in microseconds
-- ARGV[4 + 4(i-1)]  : burst tolerance of lock i, in microseconds
-- ARGV[5 + 4(i-1)]  : "1" when enforced, "0" when shadow
--
-- Time comes from the server (TIME), so every replica shares one clock.
-- Micros since 1970 are about 1.8e15 < 2^53, so Lua doubles hold them exactly.
--
-- Write rule: when an enforced lock refuses, nothing is written. Otherwise
-- every lock that allowed is written, shadow locks included.
--
-- Reply: { committed, allowed_1, new_tat_1, retry_1, remaining_1, reset_1, ... }

local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000000 + tonumber(t[2])
local n = tonumber(ARGV[1])
local steps = {}
local committed = 1

for i = 1, n do
  local base = 2 + (i - 1) * 4
  local interval = tonumber(ARGV[base])
  local cost = tonumber(ARGV[base + 1])
  local tolerance = tonumber(ARGV[base + 2])
  local enforced = ARGV[base + 3] == '1'
  local stored = redis.call('GET', KEYS[i])
  local tat = now
  if stored then
    tat = math.max(tonumber(stored), now)
  end
  local new_tat = tat + cost
  local allow_at = new_tat - tolerance
  local allowed = now >= allow_at
  local retry = 0
  local remaining = 0
  local reset = tat - now
  if allowed then
    reset = new_tat - now
    remaining = math.floor((tolerance - (new_tat - now)) / interval)
  else
    retry = allow_at - now
    new_tat = tat
  end
  if enforced and not allowed then
    committed = 0
  end
  steps[i] = { allowed and 1 or 0, new_tat, retry, remaining, reset }
end

local reply = { committed }
for i = 1, n do
  local step = steps[i]
  if committed == 1 and step[1] == 1 then
    local ttl_ms = math.ceil(step[5] / 1000)
    if ttl_ms < 1 then
      ttl_ms = 1
    end
    redis.call('SET', KEYS[i], string.format('%.0f', step[2]), 'PX', ttl_ms)
  end
  for _, value in ipairs(step) do
    table.insert(reply, value)
  end
end

return reply
