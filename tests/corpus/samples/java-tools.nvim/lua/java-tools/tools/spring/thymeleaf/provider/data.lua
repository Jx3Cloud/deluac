---@mod java-tools.tools.spring.thymeleaf.provider.data Thymeleaf vocabulary
---
---@brief [[
---The `th:` and `sec:` attributes with their docs, and the names of the Thymeleaf
---expression utilities.
---@brief ]]

local M = {}

M.ATTRIBUTES = {
  { 'th:text', 'Escaped text content: th:text="${user.name}"' },
  { 'th:utext', 'Unescaped HTML content. Only for trusted values.' },
  { 'th:each', 'Repeats the element: th:each="item, stat : ${items}"' },
  { 'th:if', 'Keeps the element when the condition holds.' },
  { 'th:unless', 'Keeps the element when the condition does not hold.' },
  { 'th:switch', 'Switch on a value; children use th:case.' },
  { 'th:case', 'A case of th:switch. th:case="*" is the default.' },
  { 'th:href', 'Link URL: th:href="@{/jobs/{id}(id=${job.id})}"' },
  { 'th:src', 'Source URL: th:src="@{/img/logo.png}"' },
  { 'th:action', 'Form action URL: th:action="@{/jobs}"' },
  { 'th:method', 'Form method. Non-GET/POST adds a hidden _method field.' },
  { 'th:object', 'Form backing object, the root of *{...}.' },
  { 'th:field', 'Binds an input to a property of th:object: th:field="*{title}"' },
  { 'th:value', 'Value attribute.' },
  { 'th:errors', 'Validation errors of a field: th:errors="*{title}"' },
  { 'th:errorclass', 'Class added when the field has errors.' },
  { 'th:fragment', 'Declares a fragment: th:fragment="header(title)"' },
  { 'th:replace', 'Replaces the element with a fragment: th:replace="~{fragments/layout :: header}"' },
  { 'th:insert', 'Inserts a fragment inside the element.' },
  { 'th:with', 'Local variables: th:with="total=${a + b}"' },
  { 'th:attr', 'Sets any attribute: th:attr="data-id=${id}"' },
  { 'th:class', 'Class attribute.' },
  { 'th:classappend', 'Appends to the class attribute.' },
  { 'th:style', 'Style attribute.' },
  { 'th:styleappend', 'Appends to the style attribute.' },
  { 'th:id', 'Id attribute.' },
  { 'th:name', 'Name attribute.' },
  { 'th:placeholder', 'Placeholder attribute.' },
  { 'th:title', 'Title attribute.' },
  { 'th:alt', 'Alt attribute.' },
  { 'th:checked', 'Checked when true.' },
  { 'th:selected', 'Selected when true.' },
  { 'th:disabled', 'Disabled when true.' },
  { 'th:readonly', 'Read-only when true.' },
  { 'th:remove', 'Removes: all, body, tag, all-but-first, none.' },
  { 'th:block', 'A tag that leaves only its content: <th:block th:each="...">' },
  { 'th:inline', 'Inlining mode: text, javascript, css, none.' },
  { 'th:onclick', 'onclick attribute.' },
  { 'th:data-*', 'Any data- attribute: th:data-id="${id}"' },
  { 'th:assert', 'Fails rendering when an expression is false.' },
  { 'th:ref', 'Fragment reference by id.' },
  { 'sec:authorize', 'Spring Security: renders when the expression allows: sec:authorize="hasRole(\'ADMIN\')"' },
  { 'sec:authentication', 'Spring Security: a property of the authentication: sec:authentication="name"' },
}

M.ATTR_DOC = {}

for _, a in ipairs(M.ATTRIBUTES) do
  M.ATTR_DOC[a[1]] = a[2]
end

M.UTILITIES = {
  '#strings',
  '#numbers',
  '#dates',
  '#temporals',
  '#lists',
  '#sets',
  '#maps',
  '#arrays',
  '#bools',
  '#objects',
  '#aggregates',
  '#messages',
  '#uris',
  '#conversions',
  '#fields',
  '#authorization',
  '#authentication',
  '#request',
  '#session',
  '#ctx',
  '#locale',
}

return M
