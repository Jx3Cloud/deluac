---@mod java-tools.tools.spring.beans.graph the bean graph
---
---@brief [[
---Which beans the project declares, what each can be injected as, and every place
---that asks for one. Built from the project index once per change, so inspections
---and navigation answer from memory.
---
---It is conservative on purpose: types that come from libraries are never judged,
---since their beans usually come from auto-configuration the index can't see.
---@brief ]]

local build = require('java-tools.tools.spring.beans.graph.build')
local query = require('java-tools.tools.spring.beans.graph.query')
local scope = require('java-tools.tools.spring.beans.graph.scope')

local M = {}

---@class java-tools.spring.Bean
---@field name string
---@field type string Simple type name.
---@field kind string Component, Service, Bean, Repository, ConfigurationProperties, ...
---@field path string
---@field row integer
---@field col integer
---@field primary boolean
---@field qualifiers table<string, boolean>
---@field provides table<string, boolean> Every simple type it can be injected as.
---@field scanned boolean Found by component scan, or declared by a @Bean method.
---@field class? java-tools.java.Type The bean's class, for component beans.
---@field conditions java-tools.spring.Conditions When it exists.

---@class java-tools.spring.Point
---@field owner string Simple name of the class that asks.
---@field path string
---@field row integer
---@field col integer
---@field name string Parameter or field name.
---@field type string Declared type.
---@field simple string
---@field qualifier? string
---@field how 'constructor'|'field'|'setter'|'bean-method'
---@field method? java-tools.java.Method
---@field field? java-tools.java.Field
---@field optional boolean Optional, ObjectProvider or Provider: may be missing.
---@field many boolean List, Set, Map or array: takes every candidate.

---@class java-tools.spring.Graph
---@field beans java-tools.spring.Bean[]
---@field points java-tools.spring.Point[]
---@field bases string[] Packages component scan covers. Empty means unknown.
---@field providers table<string, java-tools.spring.Bean[]> Beans that can be assigned to a simple type name.
---@field by_path table<string, java-tools.spring.Bean[]> Beans declared in a file.

M.supertypes = scope.supertypes
M.of = build.of
M.candidates = query.candidates
M.pick = query.pick
M.resolve = query.resolve
M.owner = query.owner
M.judgeable = query.judgeable
M.cycles = query.cycles

return M
