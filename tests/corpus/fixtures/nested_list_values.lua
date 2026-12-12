function Tree(value)
  return {
    level = 8,
    children = {{
      level = 7,
      children = {{
        level = 6,
        children = {{
          level = 5,
          children = {{
            level = 4,
            children = {{
              level = 3,
              children = {{
                level = 2,
                children = {{
                  level = 1,
                  children = {{ name = "leaf", value = value }}
                }}
              }}
            }}
          }}
        }}
      }}
    }}
  }
end

local names = {
  cool = { "ice", "silver" },
  warm = { "sand", "gold" }
}

function Pair(row)
  return {
    row.id,
    row.primary and row.index == 0 and (row.cool and "blue" or "red")
      or names[row.cool and "cool" or "warm"][row.index + 1]
  }
end
