---@mod java-tools.tools.migrate Upgrades with OpenRewrite
---
---@brief [[
---Upgrades a project with OpenRewrite's own recipes, run through its Maven or Gradle build
---without touching the build files. The upgrades offered come from the versions the project
---uses: Spring Boot, javax and jakarta, Java, JUnit, Spring Security, Hibernate, and common
---static analysis fixes.
---
---  `:Java migrate`          pick an upgrade, dry run it, review the diff, apply per file
---  `:Java migrate review`   open the diff of the last dry run again
---
---A dry run writes `rewrite.patch`. The review lists its files next to their diffs, and
---only the files you accept are applied. See |java-tools.tools.migrate.review| for the keys.
---@brief ]]

local M = {
  desc = 'Upgrade Spring Boot, Java, jakarta, JUnit and more with OpenRewrite',
}

---The last dry run, for `review`.
---@type { project: java-tools.Project, recipe: java-tools.migrate.Recipe, files: java-tools.migrate.File[] }|nil
local last

---Reviews the files of a dry run and applies the accepted ones. Runs inside `async.run`.
---@param p java-tools.Project
---@param recipe java-tools.migrate.Recipe
---@param files java-tools.migrate.File[]
local function review_and_apply(p, recipe, files)
  local async = require('java-tools.core.async')
  local apply = require('java-tools.tools.migrate.apply')
  local util = require('java-tools.core.util')

  local accepted = async.await(require('java-tools.tools.migrate.review').open, recipe, files)

  if not accepted then
    return
  end

  if next(accepted) == nil then
    return util.notify('No file accepted, nothing changed. :Java migrate review opens the diff again.')
  end

  local applied, err = apply.apply(files, accepted)

  if not applied then
    return util.warn(err)
  end

  util.scratch('java-tools://migrate/summary', apply.summary(recipe, applied, apply.reimport(p)))
end

---Picks one of the offers, with a line on what each does.
---@param offers java-tools.migrate.Recipe[]
---@return java-tools.migrate.Recipe|nil
local function pick(offers)
  local width = 0

  for _, r in ipairs(offers) do
    width = math.max(width, #r.title)
  end

  return require('java-tools.core.ui').pick_one(offers, 'Upgrade with OpenRewrite', function(r)
    return r.title .. string.rep(' ', width - #r.title + 2) .. r.desc
  end)
end

local function upgrade()
  local async = require('java-tools.core.async')
  local util = require('java-tools.core.util')
  local runner = require('java-tools.tools.migrate.runner')

  async.run(function()
    local p = require('java-tools.core.project').of(0)

    if p.build == 'none' then
      return util.warn('No Maven or Gradle build here')
    end

    if not require('java-tools.core.trust').trusted(p.root) then
      return util.warn("Running OpenRewrite runs this project's build. Trust it first with :Java trust")
    end

    local recipe = pick(require('java-tools.tools.migrate.recipes').offers(p))

    if not recipe then
      return
    end

    util.notify('Looking up the latest OpenRewrite versions')

    local versions, err = async.await(runner.resolve, p, recipe)

    if not versions then
      return util.error(err)
    end

    local files
    files, err = async.await(runner.dry_run, p, recipe, versions)

    if not files then
      return util.error(err)
    end

    if #files == 0 then
      return util.notify(recipe.title .. ': OpenRewrite found nothing to change')
    end

    last = { project = p, recipe = recipe, files = files }
    review_and_apply(p, recipe, files)
  end)
end

M.default = 'upgrade'

M.actions = {
  upgrade = {
    desc = 'Upgrade the project with an OpenRewrite recipe: dry run, review, apply per file',
    impl = upgrade,
  },
  review = {
    desc = 'Review the diff of the last OpenRewrite dry run again',
    impl = function()
      if not last then
        return require('java-tools.core.util').warn('No dry run yet. :Java migrate upgrade')
      end

      require('java-tools.core.async').run(function()
        review_and_apply(last.project, last.recipe, last.files)
      end)
    end,
  },
}

M.keys = {
  { 'uu', 'upgrade' },
  { 'ur', 'review' },
}

return M
