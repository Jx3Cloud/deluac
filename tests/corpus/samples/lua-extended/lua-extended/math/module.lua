---@meta
---Extends the `math` library.

---Represents the maximum value for an unsigned 8-bit integer.
---@type number
math.U8_MAX = 255

---Represents the minimum value for an unsigned 8-bit integer.
---@type number
math.U8_MIN = 0

---Represents the maximum value for a signed 8-bit integer.
---@type number
math.I8_MAX = 127

---Represents the minimum value for a signed 8-bit integer.
---@type number
math.I8_MIN = -128

---Represents the maximum value for an unsigned 16-bit integer.
---@type number
math.U16_MAX = 65535

---Represents the minimum value for an unsigned 16-bit integer.
---@type number
math.U16_MIN = 0

---Represents the maximum value for a signed 16-bit integer.
---@type number
math.I16_MAX = 32767

---Represents the minimum value for a signed 16-bit integer.
---@type number
math.I16_MIN = -32768

---Represents the maximum value for an unsigned 32-bit integer.
---@type number
math.U32_MAX = 4294967295

---Represents the minimum value for an unsigned 32-bit integer.
---@type number
math.U32_MIN = 0

---Represents the maximum value for a signed 32-bit integer.
---@type number
math.I32_MAX = 2147483647

---Represents the minimum value for a signed 32-bit integer.
---@type number
math.I32_MIN = -2147483648

---Represents the maximum value for an unsigned 64-bit integer.
---@type number
math.U64_MAX = 1.844674407371e+19

---Represents the minimum value for an unsigned 64-bit integer.
---@type number
math.U64_MIN = 0

---Represents the maximum value for a signed 64-bit integer.
---@type number
math.I64_MAX = 9223372036854775807

---Represents the minimum value for a signed 64-bit integer.
---@type number
math.I64_MIN = -9223372036854775808

---Represents the maximum value for a 32-bit floating-point number.
---@type number
math.F32_MAX = 3.4028235e+38

---Represents the minimum value for a 32-bit floating-point number.
---@type number
math.F32_MIN = -3.4028235e+38

---Represents the maximum value for a 64-bit floating-point number.
---@type number
math.F64_MAX = 1.7976931348623e+308

---Represents the minimum value for a 64-bit floating-point number.
---@type number
math.F64_MIN = -1.7976931348623e+308

---Represents the mathematical constant PI.
---@type number
math.PI = 3.1415926535898

---Represents the mathematical constant TAU, which is equal to 2 * math.PI.
---@type number
math.TAU = 6.2831853071796

---Represents the value of PI divided by 2.
---@type number
math.FRAC_PI_2 = 1.5707963267949

---Represents the value of PI divided by 3.
---@type number
math.FRAC_PI_3 = 1.0471975511966

---Represents the value of PI divided by 4.
---@type number
math.FRAC_PI_4 = 0.78539816339745

---Represents the value of PI divided by 6.
---@type number
math.FRAC_PI_6 = 0.5235987755983

---Represents the value of PI divided by 8.
---@type number
math.FRAC_PI_8 = 0.39269908169872

---Represents the value of 1 divided by PI.
---@type number
math.FRAC_1_PI = 0.31830988618379

---Represents the value of 2 divided by PI.
---@type number
math.FRAC_2_PI = 0.63661977236758

---Represents the value of 2 divided by the square root of PI.
---@type number
math.FRAC_2_SQRT_PI = 1.1283791670955

---Represents the square root of 2.
---@type number
math.SQRT_2 = 1.4142135623731

---Represents the value of 1 divided by the square root of 2.
---@type number
math.FRAC_1_SQRT_2 = 0.70710678118655

---Represents the mathematical constant e (Euler's number).
---@type number
math.E = 2.718281828459

---Represents the logarithm of 10 to the base 2.
---@type number
math.LOG2_10 = 3.3219280948874

---Represents the logarithm of e (Euler's number) to the base 2.
---@type number
math.LOG2_E = 1.442695040889

---Represents the logarithm of 2 to the base 10.
---@type number
math.LOG10_2 = 0.30102999566398

---Represents the logarithm of e (Euler's number) to the base 10.
---@type number
math.LOG10_E = 0.43429448190325

---Represents the natural logarithm of 2.
---@type number
math.LN_2 = 0.69314718055995

---Represents the natural logarithm of 10.
---@type number
math.LN_10 = 2.302585092994

---Represents the conversion factor from degrees to radians which is equal to math.PI / 180.
---@type number
math.DEG2RAD = 0.017453292519943

---Represents the conversion factor from radians to degrees which is equal to 180 / math.PI.
---@type number
math.RAD2DEG = 57.295779513082

---Represents the smallest positive number that can be represented by a floating-point value.
---@type number
math.EPSILON = 1.401298e-45

---@version 5.1, JIT
---
---Map a value `x` from one range [x1;x2] to another range [x3;x4].
---
---@param x number
---@param x1 number
---@param x2 number
---@param x3 number
---@param x4 number
---@return number
---@nodiscard
function math.map(x, x1, x2, x3, x4)
    assert_argument_type(x, "number", 1)
    assert_argument_type(x1, "number", 2)
    assert_argument_type(x2, "number", 3)
    assert_argument_type(x3, "number", 4)
    assert_argument_type(x4, "number", 5)

    return x3 + ((x - x1) * (x4 - x3)) / (x2 - x1)
end

---@version 5.1, JIT
---
---Normalizes a value `x` from one range [min;max] to another range [0;1].
---
---@param x number
---@param min number
---@param max number
---@return number
---@nodiscard
---@see math.map
function math.normalize(x, min, max)
    assert_argument_type(x, "number", 1)
    assert_argument_type(min, "number", 2)
    assert_argument_type(max, "number", 3)

    return math.map(x, min, max, 0, 1)
end

---@version 5.1, JIT
---
---Returns the closest integral value from the provided value `x`.
---
---@param x number
---@return integer
---@nodiscard
function math.round(x)
    assert_argument_type(x, "number", 1)

    return x >= 0 and math.floor(x + 0.5) or math.ceil(x - 0.5)
end

---@version 5.1, JIT
---
---Returns the factorial of the provided number.
---
---@param x number
---@return integer
---@nodiscard
function math.fact(x)
    if x == 0 then
        return 1
    else
        return x * math.fact(x - 1)
    end
end

---@version 5.1, JIT
---
---Returns `true` if the provided value is within the bounds of `[min;max]`, `false` otherwise.
---It should be noted that the min and max are included in the comparaison.
---
---@param x number
---@param min number
---@param max number
---@return boolean
---@nodiscard
function math.in_range(x, min, max)
    assert_argument_type(x, "number", 1)
    assert_argument_type(min, "number", 1)
    assert_argument_type(max, "number", 1)

    return x >= min and x <= max
end

---@version 5.1, JIT
---
---Returns `true` if the provided «point» (i.e., first two arguments `x` and `y`) is within the bounds of
---the rectangle defined by `[x1,y1;x2,y2;x3,y3;x4,y4]`, `false` otherwise.
---
---@param x number
---@param y number
---@param x1 number
---@param y1 number
---@param x2 number
---@param y2 number
---@param x3 number
---@param y3 number
---@param x4 number
---@param y4 number
---@return boolean
---@nodiscard
---@see math.in_range
function math.in_rect(x, y, x1, y1, x2, y2, x3, y3, x4, y4)
    assert_argument_type(x, "number", 1)
    assert_argument_type(y, "number", 2)
    assert_argument_type(x1, "number", 3)
    assert_argument_type(y1, "number", 4)
    assert_argument_type(x2, "number", 5)
    assert_argument_type(y2, "number", 6)
    assert_argument_type(x3, "number", 7)
    assert_argument_type(y3, "number", 8)
    assert_argument_type(x4, "number", 9)
    assert_argument_type(y4, "number", 10)

    local d1 = (x - x1) * (y2 - y1) - (y - y1) * (x2 - x1)
    local d2 = (x - x2) * (y3 - y2) - (y - y2) * (x3 - x2)
    local d3 = (x - x3) * (y4 - y3) - (y - y3) * (x4 - x3)
    local d4 = (x - x4) * (y1 - y4) - (y - y4) * (x1 - x4)

    return (d1 >= 0 and d2 >= 0 and d3 >= 0 and d4 >= 0) or (d1 <= 0 and d2 <= 0 and d3 <= 0 and d4 <= 0)
end

---@version 5.1, JIT
---
---Calculates the sum of a sequence of values, the values can be inside a table .
---
---@param list number[]
---@return number
function math.sum(list)
    assert_argument_type(list, "table", 1)

    return table.reduce(list, function(acc, value)
        return acc + value
    end, 0)
end

---@version 5.1, JIT
---
---Calculates the arithmetic mean (i.e., the average) of a set of values.
---
---@param list number[]
---@return number
function math.average(list)
    assert_argument_type(list, "table", 1)

    return math.sum(list) / #list
end

---@version 5.1, JIT
---
---Calculates the geometric mean of a set of values.
---
---@param list number[]
---@return number
function math.geometric_mean(list)
    assert_argument_type(list, "table", 1)

    local product = table.reduce(list, function(acc, value)
        return acc * value
    end, 1)

    return math.pow(product, (1 / #list))
end

---@version 5.1, JIT
---
---Calculates the harmonic mean of a set of values.
---
---@param list number[]
---@return number
function math.harmonic_mean(list)
    assert_argument_type(list, "table", 1)

    local invert_sum = table.reduce(list, function(acc, value)
        return acc + (1 / value)
    end)

    return (#list / invert_sum)
end

---@version 5.1, JIT
---
---Calculates the quadratic mean of a set of values.
---
---@param list number[]
---@return number
function math.quadratic_mean(list)
    assert_argument_type(list, "table", 1)

    local squares = table.reduce(list, function(acc, value)
        return acc + (value * value)
    end)

    return math.sqrt((1 / #list) * squares)
end

---@version 5.1, JIT
---
---Calculates the weighted mean of a set of values.
---
---@param x number[] an array of numbers
---@param w number[] an array of number weights for each value
---@return number the weighted mean
function math.weighted_mean(x, w)
    assert_argument_type(x, "table", 1)
    assert_argument_type(w, "table", 2)

    local sums = table.reduce(x, function(acc, value, index)
        return acc + (value * w[index])
    end, 0)

    return sums / math.sum(w)
end

---@version 5.1, JIT
---
---Calculates the midrange mean of a set of values.
---
---@param list number[]
---@return number
function math.midrange_mean(list)
    assert_argument_type(list, "table", 1)

    local min = 0
    local max = 0

    if #list > 0 then
        min = math.min(unpack(list))
        max = math.max(unpack(list))
    end

    return 0.5 * (min + max)
end

---@version 5.1, JIT
---
---Calculates the energetic mean of a set of values.
---
---@param list number[]
---@return number
function math.energetic_mean(list)
    assert_argument_type(list, "table", 1)

    local sums = table.reduce(list, function(acc, value)
        return acc + math.pow(10, value / 10)
    end, 0)

    return 10 * math.log10((1 / #list) * sums)
end

---@version 5.1, JIT
---
---Returns the number x clamped between the numbers min and max.
---
---@param x number
---@param min? number
---@param max? number
---@return number clamped between min and max
function math.clamp(x, min, max)
    assert_argument_type(x, "number", 1)

    min, max = min or 0, max or 1
    return x < min and min or (x > max and max or x)
end

---@version 5.1, JIT
---
---Linear interpolation or 2 numbers.
---
---@param a number
---@param b number
---@param amount number
---@return number
function math.lerp(a, b, amount)
    assert_argument_type(a, "number", 1)
    assert_argument_type(b, "number", 2)
    assert_argument_type(amount, "number", 3)

    return a + (b - a) * math.clamp(amount, 0, 1)
end

---@version 5.1, JIT
---
---Smooth.
---
---@param a number
---@param b number
---@param amount number
---@return number
function math.smooth(a, b, amount)
    assert_argument_type(a, "number", 1)
    assert_argument_type(b, "number", 2)
    assert_argument_type(amount, "number", 3)

    local t = math.clamp(amount, 0, 1)
    local m = t * t * (3 - 2 * t)
    return a + (b - a) * m
end

---@version 5.1, JIT
---
---Approximately the same
---
---@param a number
---@param b number
---@return boolean
function math.approximately(a, b)
    assert_argument_type(a, "number", 1)
    assert_argument_type(b, "number", 2)

    return math.abs(b - a) < math.max(1e-6 * math.max(math.abs(a), math.abs(b)), 1.121039e-44)
end

---@version 5.1, JIT
---
---Is x a number.
---
---@param x number
---@return boolean
function math.is_number(x)
    return type(x) == "number" and x == x and x ~= math.huge
end

---@version 5.1, JIT
---
---Is x an integer.
---
---@param x number
---@return boolean
function math.is_integer(x)
    return type(x) == "number" and x == math.round(x)
end

---@version 5.1, JIT
---
---Is x unsigned.
---
---@param x number
---@return boolean
function math.is_unsigned(x)
    return type(x) == "number" and x >= 0
end
