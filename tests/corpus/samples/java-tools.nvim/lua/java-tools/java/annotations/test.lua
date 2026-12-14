---@type java-tools.java.AnnotationSection[]
return {
  {
    group = 'JUnit',
    base = 'https://docs.junit.org/current/api/org.junit.jupiter.api/org/junit/jupiter/api/',
    package = 'org.junit',
    docs = {
      Test = { 'A test method.', 'Test.html' },
      ParameterizedTest = {
        'Runs once per argument set from a source like @ValueSource or @CsvSource.',
        'https://docs.junit.org/current/writing-tests/parameterized-classes-and-tests.html',
      },
      BeforeEach = { 'Runs before each test.', 'BeforeEach.html' },
      AfterEach = { 'Runs after each test.', 'AfterEach.html' },
      BeforeAll = { 'Runs once before all tests. Static unless the class is PER_CLASS.', 'BeforeAll.html' },
      AfterAll = { 'Runs once after all tests.', 'AfterAll.html' },
      DisplayName = { 'Name shown in reports.', 'DisplayName.html' },
      Disabled = { 'Skips the test.', 'Disabled.html' },
      Nested = { 'An inner class of tests.', 'Nested.html' },
      Tag = { 'Tags tests for filtering.', 'Tag.html' },
      Mock = {
        'Mockito creates a mock. Needs @ExtendWith(MockitoExtension.class).',
        'https://javadoc.io/doc/org.mockito/mockito-core/latest/org.mockito/org/mockito/Mock.html',
      },
      InjectMocks = {
        'Mockito builds the class under test with the mocks.',
        'https://javadoc.io/doc/org.mockito/mockito-core/latest/org.mockito/org/mockito/InjectMocks.html',
      },
      ExtendWith = {
        'Registers JUnit extensions, like MockitoExtension or SpringExtension.',
        'extension/ExtendWith.html',
      },
    },
  },
}
