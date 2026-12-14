---@mod java-tools.tools.liquibase.spec change types and their attributes
---
---@brief [[
---What completion offers in changelogs: change types with a line of docs, the
---attributes of each, and which attributes name a table or a column.
---@brief ]]

local M = {}

---Change types and their attributes. `columns` marks types that take nested columns.
M.CHANGES = {
  createTable = {
    doc = 'Create a table with its columns',
    attrs = { 'tableName', 'schemaName', 'catalogName', 'remarks', 'tablespace', 'ifNotExists' },
    columns = true,
  },
  addColumn = {
    doc = 'Add columns to an existing table',
    attrs = { 'tableName', 'schemaName', 'catalogName' },
    columns = true,
  },
  dropColumn = { doc = 'Drop a column', attrs = { 'tableName', 'columnName', 'schemaName', 'catalogName' } },
  renameColumn = {
    doc = 'Rename a column',
    attrs = { 'tableName', 'oldColumnName', 'newColumnName', 'columnDataType', 'remarks', 'schemaName' },
  },
  renameTable = { doc = 'Rename a table', attrs = { 'oldTableName', 'newTableName', 'schemaName' } },
  dropTable = { doc = 'Drop a table', attrs = { 'tableName', 'cascadeConstraints', 'schemaName' } },
  addForeignKeyConstraint = {
    doc = 'Add a foreign key',
    attrs = {
      'baseTableName',
      'baseColumnNames',
      'constraintName',
      'referencedTableName',
      'referencedColumnNames',
      'onDelete',
      'onUpdate',
      'deferrable',
      'initiallyDeferred',
      'validate',
    },
  },
  dropForeignKeyConstraint = { doc = 'Drop a foreign key', attrs = { 'baseTableName', 'constraintName' } },
  addPrimaryKey = { doc = 'Add a primary key', attrs = { 'tableName', 'columnNames', 'constraintName' } },
  dropPrimaryKey = { doc = 'Drop the primary key', attrs = { 'tableName', 'constraintName' } },
  addNotNullConstraint = {
    doc = 'Make a column NOT NULL',
    attrs = { 'tableName', 'columnName', 'columnDataType', 'defaultNullValue', 'constraintName' },
  },
  dropNotNullConstraint = {
    doc = 'Make a column nullable',
    attrs = { 'tableName', 'columnName', 'columnDataType' },
  },
  modifyDataType = { doc = 'Change the type of a column', attrs = { 'tableName', 'columnName', 'newDataType' } },
  addDefaultValue = {
    doc = 'Set the default of a column',
    attrs = {
      'tableName',
      'columnName',
      'defaultValue',
      'defaultValueNumeric',
      'defaultValueBoolean',
      'defaultValueComputed',
    },
  },
  dropDefaultValue = { doc = 'Drop the default of a column', attrs = { 'tableName', 'columnName' } },
  createIndex = {
    doc = 'Create an index',
    attrs = { 'tableName', 'indexName', 'unique', 'clustered', 'tablespace' },
    columns = true,
  },
  dropIndex = { doc = 'Drop an index', attrs = { 'tableName', 'indexName' } },
  addUniqueConstraint = {
    doc = 'Add a unique constraint',
    attrs = { 'tableName', 'columnNames', 'constraintName', 'deferrable', 'initiallyDeferred' },
  },
  dropUniqueConstraint = { doc = 'Drop a unique constraint', attrs = { 'tableName', 'constraintName' } },
  createSequence = {
    doc = 'Create a sequence',
    attrs = { 'sequenceName', 'startValue', 'incrementBy', 'minValue', 'maxValue', 'cycle', 'dataType' },
  },
  dropSequence = { doc = 'Drop a sequence', attrs = { 'sequenceName' } },
  createView = { doc = 'Create a view', attrs = { 'viewName', 'selectQuery', 'replaceIfExists', 'fullDefinition' } },
  dropView = { doc = 'Drop a view', attrs = { 'viewName' } },
  insert = { doc = 'Insert a row', attrs = { 'tableName' }, columns = true },
  update = { doc = 'Update rows', attrs = { 'tableName', 'where' }, columns = true },
  delete = { doc = 'Delete rows', attrs = { 'tableName', 'where' } },
  loadData = {
    doc = 'Load rows from a CSV file',
    attrs = { 'tableName', 'file', 'relativeToChangelogFile', 'separator', 'encoding' },
    columns = true,
  },
  sql = { doc = 'Run SQL', attrs = { 'sql', 'splitStatements', 'stripComments', 'endDelimiter', 'dbms' } },
  sqlFile = {
    doc = 'Run a SQL file',
    attrs = { 'path', 'relativeToChangelogFile', 'splitStatements', 'stripComments', 'encoding', 'dbms' },
  },
  tagDatabase = { doc = 'Tag the database for rollbacks', attrs = { 'tag' } },
}

M.COLUMN = {
  'name',
  'type',
  'value',
  'valueNumeric',
  'valueBoolean',
  'valueDate',
  'valueComputed',
  'defaultValue',
  'defaultValueNumeric',
  'defaultValueBoolean',
  'defaultValueComputed',
  'autoIncrement',
  'startWith',
  'incrementBy',
  'remarks',
  'constraints',
}

M.CONSTRAINTS = {
  'primaryKey',
  'primaryKeyName',
  'nullable',
  'notNullConstraintName',
  'unique',
  'uniqueConstraintName',
  'foreignKeyName',
  'references',
  'referencedTableName',
  'referencedColumnNames',
  'deleteCascade',
  'checkConstraint',
}

M.CHANGESET = {
  'id',
  'author',
  'changes',
  'comment',
  'context',
  'labels',
  'dbms',
  'runOnChange',
  'runAlways',
  'failOnError',
  'runInTransaction',
  'preConditions',
  'rollback',
}

M.TOP = { 'changeSet', 'include', 'includeAll', 'property', 'preConditions' }

---Attributes whose value is a table name.
M.TABLE_ATTRS = {
  tableName = true,
  baseTableName = true,
  referencedTableName = true,
  oldTableName = true,
}

---Attributes whose value is a column of the change's table. The value is the
---attribute that names that table.
M.COLUMN_ATTRS = {
  columnName = 'tableName',
  oldColumnName = 'tableName',
  columnNames = 'tableName',
  baseColumnNames = 'baseTableName',
  referencedColumnNames = 'referencedTableName',
}

M.TYPES = {
  'bigint',
  'int',
  'smallint',
  'boolean',
  'varchar(255)',
  'text',
  'char(1)',
  'decimal(19, 2)',
  'double',
  'float',
  'date',
  'time',
  'timestamp',
  'datetime',
  'uuid',
  'blob',
  'clob',
  'currency',
}

return M
