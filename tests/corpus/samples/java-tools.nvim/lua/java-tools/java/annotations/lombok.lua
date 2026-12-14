---@type java-tools.java.AnnotationSection[]
return {
  {
    group = 'Lombok',
    base = 'https://projectlombok.org/features/',
    package = 'lombok',
    docs = {
      Getter = { 'Generates getters.', 'GetterSetter' },
      Setter = { 'Generates setters.', 'GetterSetter' },
      Data = {
        '@Getter @Setter @ToString @EqualsAndHashCode @RequiredArgsConstructor. Avoid on JPA entities.',
        'Data',
      },
      Value = {
        'An immutable class: final fields, getters, equals, hashCode, toString, all-args constructor.',
        'Value',
      },
      Builder = { 'Generates a builder: Type.builder().a(1).build().', 'Builder' },
      NoArgsConstructor = { 'Generates a constructor without arguments. JPA entities need one.', 'constructor' },
      AllArgsConstructor = { 'Generates a constructor with every field.', 'constructor' },
      RequiredArgsConstructor = {
        'Constructor for final and @NonNull fields. Handy for constructor injection.',
        'constructor',
      },
      ToString = { 'Generates toString(). Exclude lazy relations on entities.', 'ToString' },
      EqualsAndHashCode = { 'Generates equals and hashCode. On entities, compare by id only.', 'EqualsAndHashCode' },
      Slf4j = { 'Adds private static final org.slf4j.Logger log.', 'log' },
      Log4j2 = { 'Adds a Log4j2 logger named log.', 'log' },
      NonNull = { 'Null check on parameters and setters.', 'NonNull' },
      SneakyThrows = { 'Throws checked exceptions without declaring them.', 'SneakyThrows' },
      With = { 'Generates withX methods that return a copy.', 'With' },
      Singular = { 'Builder adds one element at a time to a collection.', 'BuilderSingular' },
      Cleanup = { 'Closes the resource at the end of the scope.', 'Cleanup' },
      Accessors = { 'Accessor naming: fluent, chain, prefix.', 'experimental/Accessors' },
      FieldDefaults = {
        'Default modifiers for fields, like makeFinal and level = PRIVATE.',
        'experimental/FieldDefaults',
      },
      SuperBuilder = { 'A builder that works with inheritance.', 'SuperBuilder' },
    },
  },
}
