---@mod java-tools.config plugin configuration
---
---@brief [[
---
---java-tools is a filetype plugin and needs no `setup` call.
---Set `vim.g.java_tools` before the first Java buffer opens to configure it.
---
---Example:
---
--->lua
------@type java-tools.Opts
---vim.g.java_tools = {
---  jdtls = {
---    jvm_args = { '-Xmx4g' },
---    settings = { java = { format = { enabled = false } } },
---  },
---  keymaps = { prefix = '<leader>j' },
---  ui = { inlay_hints = true },
---  tools = {
---    thymeleaf = { enabled = false },
---    maven = { offline = true },
---  },
---}
---<
---
---`vim.g.java_tools` can also be a function that returns the table.
---
---Client fields this plugin doesn't set, like `on_attach`, can go in |vim.lsp.config()|
---under the names `jdtls`, `spring-boot` and `java-tools`.
---
---@brief ]]

local config = {}

---@type java-tools.Opts | fun():java-tools.Opts | nil
vim.g.java_tools = vim.g.java_tools

---@class java-tools.Opts
---@field install? java-tools.install.Opts Where the servers go and which versions.
---@field java? string Java executable that runs the servers. Must be 21 or newer. Found from JAVA_HOME, PATH and the
---usual JDK folders by default.
---@field runtimes? 'auto'|java-tools.Runtime[] JDKs your projects can build with. `auto` finds them in SDKMAN,
---/usr/lib/jvm, ~/.jdks and JAVA_HOME.
---@field trusted? string[]|boolean Folders whose projects import their build without asking, like `{ '~/Code' }`.
---`true` trusts every project. See |java-tools.trust|.
---@field jdtls? java-tools.jdtls.Opts
---@field keymaps? java-tools.keymaps.Opts|false Buffer keys in Java buffers. `false` sets none.
---@field ui? java-tools.ui.Opts What is drawn inside Java buffers. `:Java ui` switches it for the session.
---@field tools? table<string, java-tools.tool.Opts> Options per tool, by folder name. Every tool takes `enabled`.

---@class java-tools.install.Opts
---@field dir? string Where servers are installed. Default stdpath('data')/java-tools.
---@field auto? boolean Install missing servers on the first Java buffer. Default true.
---@field versions? table<string, string> Pin a version per component: jdtls, lombok, java_debug, java_test,
---spring_boot.

---@class java-tools.Runtime
---@field name string Like `JavaSE-21`.
---@field path string The JDK home.
---@field default? boolean

---@class java-tools.jdtls.Opts
---@field jvm_args? string[] Extra JVM arguments for jdtls.
---@field settings? table Merged into the `java` settings jdtls gets. See the vscode-java settings for names.
---@field root_markers? string[] Files that mark a project root, most specific first.
---@field workspace_dir? string Where jdtls keeps its per-project data. Default stdpath('cache')/java-tools/workspaces.
---@field lombok? boolean Load Lombok into jdtls. Default true.
---@field build? 'maven'|'gradle' Which build jdtls imports when a project has both. By default the one with a wrapper,
---Maven on a tie.
---@field protobuf? 'ask'|'generate'|'skip' What to do when a project has `.proto` files and no generated Java for them:
---ask each time jdtls offers to generate (default), generate at once, or skip it and never ask.

---@class java-tools.keymaps.Opts
---@field prefix? string Leader for every tool key. Default `<leader>j`.
---@field [string] string|false Set a key by `tool.action`, like `['test.nearest'] = '<leader>tt'`, for any action,
---or `false` to drop it.

---@class java-tools.ui.Opts
---@field lenses? boolean Code lenses of jdtls, the plugin and Spring, at the end of their line. Default true.
---@field inlay_hints? boolean LSP inlay hints in Java buffers. Default false.
---@field inline_hints? boolean End-of-line text of the plugin's HINT diagnostics. Default true.

---@class java-tools.tool.Opts
---@field enabled? boolean

return config
