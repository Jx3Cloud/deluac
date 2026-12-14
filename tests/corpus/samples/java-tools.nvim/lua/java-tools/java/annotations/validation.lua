---@type java-tools.java.AnnotationSection[]
return {
  {
    group = 'Bean Validation',
    base = 'https://jakarta.ee/specifications/bean-validation/3.1/apidocs/jakarta/validation/constraints/',
    package = 'jakarta.validation',
    docs = {
      NotNull = { 'Must not be null.', 'NotNull.html' },
      NotBlank = { 'Must contain a non-whitespace character.', 'NotBlank.html' },
      NotEmpty = { 'Must not be null or empty.', 'NotEmpty.html' },
      Size = { 'Length or size between min and max.', 'Size.html' },
      Min = { 'Number at least the value.', 'Min.html' },
      Max = { 'Number at most the value.', 'Max.html' },
      Email = { 'Must be a well-formed email address.', 'Email.html' },
      Pattern = { 'Must match the regular expression.', 'Pattern.html' },
      Positive = { 'Must be greater than 0.', 'Positive.html' },
      Past = { 'Must be a date in the past.', 'Past.html' },
      Future = { 'Must be a date in the future.', 'Future.html' },
      Valid = {
        'Validates the nested object too.',
        'https://jakarta.ee/specifications/bean-validation/3.1/apidocs/jakarta/validation/Valid.html',
      },
    },
  },
}
