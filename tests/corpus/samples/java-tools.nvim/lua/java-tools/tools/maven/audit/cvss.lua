---@mod java-tools.tools.maven.audit.cvss CVSS scores
---
---@brief [[
---Computes the base score of a CVSS v3 vector, the `CVSS:3.1/AV:N/...` strings OSV carries,
---and names the severity level a score belongs to. Advisories that only have a v4 vector or
---a label fall back to the label their database gives.
---@brief ]]

local M = {}

local WEIGHTS = {
  AV = { N = 0.85, A = 0.62, L = 0.55, P = 0.2 },
  AC = { L = 0.77, H = 0.44 },
  UI = { N = 0.85, R = 0.62 },
  CIA = { H = 0.56, L = 0.22, N = 0 },
}

-- Privilege weights depend on whether the scope changes.
local PRIVILEGES = {
  U = { N = 0.85, L = 0.62, H = 0.27 },
  C = { N = 0.85, L = 0.68, H = 0.5 },
}

---Rounds up to one decimal, the way the CVSS v3.1 specification does it.
---@param x number
---@return number
local function round_up(x)
  local scaled = math.floor(x * 100000 + 0.5)

  if scaled % 10000 == 0 then
    return scaled / 100000
  end

  return (math.floor(scaled / 10000) + 1) / 10
end

---@param vector string
---@return table<string, string>|nil metrics
local function metrics_of(vector)
  if not (vector:match('^CVSS:3%.[01]/')) then
    return nil
  end

  local metrics = {}

  for key, value in vector:gmatch('/(%a+):(%a)') do
    metrics[key] = value
  end

  return metrics
end

---The base score, 0 to 10, of a CVSS v3 vector.
---@param vector string
---@return number|nil score Nil when the vector is not v3 or is incomplete.
function M.score(vector)
  local m = metrics_of(vector)

  if not (m and m.S and PRIVILEGES[m.S]) then
    return nil
  end

  local av, ac, ui = WEIGHTS.AV[m.AV], WEIGHTS.AC[m.AC], WEIGHTS.UI[m.UI]
  local pr = PRIVILEGES[m.S][m.PR]
  local c, i, a = WEIGHTS.CIA[m.C], WEIGHTS.CIA[m.I], WEIGHTS.CIA[m.A]

  if not (av and ac and ui and pr and c and i and a) then
    return nil
  end

  local iss = 1 - (1 - c) * (1 - i) * (1 - a)
  local impact = 6.42 * iss

  if m.S == 'C' then
    impact = 7.52 * (iss - 0.029) - 3.25 * (iss - 0.02) ^ 15
  end

  if impact <= 0 then
    return 0
  end

  local total = impact + 8.22 * av * ac * pr * ui

  return round_up(math.min(m.S == 'C' and 1.08 * total or total, 10))
end

---The severity level a score belongs to.
---@param score number
---@return 'critical'|'high'|'medium'|'low'|'none'
function M.level(score)
  if score >= 9 then
    return 'critical'
  elseif score >= 7 then
    return 'high'
  elseif score >= 4 then
    return 'medium'
  elseif score > 0 then
    return 'low'
  end

  return 'none'
end

return M
