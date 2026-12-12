function SelectValue(flag, row, read, backup)
  local value = not flag and read(row.first or backup()) or row.second or backup()
  return value, row
end

function UpdateValue(flag, row, read, backup)
  flag = not flag and read() or backup()
  return flag, row
end

function SeparateValue(flag, row, read, backup)
  local value
  if flag then
    value = read(row.first) or backup()
  else
    value = backup()
  end
  return value, row
end

function SelectBoth(flag, row, read, backup)
  return (flag or read(row.first or backup())) and backup()
end

function SelectEither(flag, row, read, backup)
  return (row and flag or read(row and row.first or backup())) and backup()
end
