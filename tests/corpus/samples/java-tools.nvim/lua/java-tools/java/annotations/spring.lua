---@type java-tools.java.AnnotationSection[]
return {
  {
    group = 'Spring',
    base = 'https://docs.spring.io/spring-framework/docs/current/javadoc-api/',
    package = 'org.springframework',
    docs = {
      Component = {
        'Marks a class as a Spring bean found by component scanning.',
        'org/springframework/stereotype/Component.html',
      },
      Service = { 'A @Component that holds business logic.', 'org/springframework/stereotype/Service.html' },
      Repository = {
        'A @Component for data access. Persistence exceptions are translated to DataAccessException.',
        'org/springframework/stereotype/Repository.html',
      },
      Controller = {
        'A @Component that handles web requests and returns views.',
        'org/springframework/stereotype/Controller.html',
      },
      RestController = {
        '@Controller + @ResponseBody: every handler writes its return value to the response body.',
        'org/springframework/web/bind/annotation/RestController.html',
      },
      Configuration = {
        'A class that declares @Bean methods. Proxied so inter-bean calls return the same bean.',
        'org/springframework/context/annotation/Configuration.html',
      },
      Bean = {
        'The method returns a bean managed by the container. The bean name is the method name.',
        'org/springframework/context/annotation/Bean.html',
      },
      Autowired = {
        'Injects a bean by type. Prefer constructor injection; a single constructor needs no @Autowired.',
        'org/springframework/beans/factory/annotation/Autowired.html',
      },
      Qualifier = {
        'Picks one bean when several have the same type.',
        'org/springframework/beans/factory/annotation/Qualifier.html',
      },
      Primary = {
        'This bean wins when several have the same type.',
        'org/springframework/context/annotation/Primary.html',
      },
      Value = {
        'Injects a property or SpEL value: @Value("${app.name:default}").',
        'org/springframework/beans/factory/annotation/Value.html',
      },
      Profile = {
        'The bean only exists when one of the given profiles is active.',
        'org/springframework/context/annotation/Profile.html',
      },
      Scope = {
        'Bean scope: singleton (default), prototype, request, session...',
        'org/springframework/context/annotation/Scope.html',
      },
      Lazy = {
        'Creates the bean on first use instead of at startup.',
        'org/springframework/context/annotation/Lazy.html',
      },
      Import = { 'Imports other @Configuration classes.', 'org/springframework/context/annotation/Import.html' },
      ComponentScan = {
        'Packages to scan for components.',
        'org/springframework/context/annotation/ComponentScan.html',
      },
      Transactional = {
        'Runs the method in a transaction. Only works on public methods called through the proxy, '
          .. 'not from the same class.',
        'org/springframework/transaction/annotation/Transactional.html',
      },
      Async = {
        'Runs the method on a task executor. Needs @EnableAsync.',
        'org/springframework/scheduling/annotation/Async.html',
      },
      Scheduled = {
        'Runs the method on a schedule: fixedRate, fixedDelay or cron. Needs @EnableScheduling.',
        'org/springframework/scheduling/annotation/Scheduled.html',
      },
      EventListener = {
        'The method handles application events of its parameter type.',
        'org/springframework/context/event/EventListener.html',
      },
      TransactionalEventListener = {
        'Handles the event at a transaction phase, AFTER_COMMIT by default.',
        'org/springframework/transaction/event/TransactionalEventListener.html',
      },
      Cacheable = {
        'Caches the result by arguments. Needs @EnableCaching.',
        'org/springframework/cache/annotation/Cacheable.html',
      },
      CacheEvict = { 'Removes entries from a cache.', 'org/springframework/cache/annotation/CacheEvict.html' },
      RequestMapping = {
        'Maps requests to a handler by path, method, params, headers, consumes and produces.',
        'org/springframework/web/bind/annotation/RequestMapping.html',
      },
      GetMapping = {
        'Maps HTTP GET requests to the method.',
        'org/springframework/web/bind/annotation/GetMapping.html',
      },
      PostMapping = {
        'Maps HTTP POST requests to the method.',
        'org/springframework/web/bind/annotation/PostMapping.html',
      },
      PutMapping = {
        'Maps HTTP PUT requests to the method.',
        'org/springframework/web/bind/annotation/PutMapping.html',
      },
      DeleteMapping = {
        'Maps HTTP DELETE requests to the method.',
        'org/springframework/web/bind/annotation/DeleteMapping.html',
      },
      PatchMapping = {
        'Maps HTTP PATCH requests to the method.',
        'org/springframework/web/bind/annotation/PatchMapping.html',
      },
      PathVariable = {
        'Binds a {placeholder} of the URL path.',
        'org/springframework/web/bind/annotation/PathVariable.html',
      },
      RequestParam = {
        'Binds a query or form parameter.',
        'org/springframework/web/bind/annotation/RequestParam.html',
      },
      RequestBody = {
        'Reads the request body with a message converter (JSON by default).',
        'org/springframework/web/bind/annotation/RequestBody.html',
      },
      RequestHeader = { 'Binds a request header.', 'org/springframework/web/bind/annotation/RequestHeader.html' },
      ResponseBody = {
        'Writes the return value to the response body instead of resolving a view.',
        'org/springframework/web/bind/annotation/ResponseBody.html',
      },
      ResponseStatus = {
        'Sets the HTTP status of the response.',
        'org/springframework/web/bind/annotation/ResponseStatus.html',
      },
      ExceptionHandler = {
        'Handles exceptions thrown by handlers of this controller, or all with @ControllerAdvice.',
        'org/springframework/web/bind/annotation/ExceptionHandler.html',
      },
      ControllerAdvice = {
        'Shares @ExceptionHandler, @ModelAttribute and @InitBinder methods across controllers.',
        'org/springframework/web/bind/annotation/ControllerAdvice.html',
      },
      RestControllerAdvice = {
        '@ControllerAdvice + @ResponseBody.',
        'org/springframework/web/bind/annotation/RestControllerAdvice.html',
      },
      ModelAttribute = {
        'Adds the return value to the model, or binds request data to a parameter.',
        'org/springframework/web/bind/annotation/ModelAttribute.html',
      },
      CrossOrigin = {
        'Allows cross-origin requests to the handler.',
        'org/springframework/web/bind/annotation/CrossOrigin.html',
      },
      Validated = {
        'Validates arguments with groups, and enables method validation on the class.',
        'org/springframework/validation/annotation/Validated.html',
      },
      PreAuthorize = {
        'Checks a SpEL expression before the call: @PreAuthorize("hasRole(\'ADMIN\')"). Needs @EnableMethodSecurity.',
        'https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html',
      },
      EnableWebSecurity = {
        'Turns on Spring Security web configuration.',
        'https://docs.spring.io/spring-security/reference/servlet/configuration/java.html',
      },
      EnableMethodSecurity = {
        'Turns on @PreAuthorize, @PostAuthorize and friends.',
        'https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html',
      },
    },
  },
  {
    group = 'Spring Boot',
    base = 'https://docs.spring.io/spring-boot/api/java/',
    package = 'org.springframework.boot',
    docs = {
      SpringBootApplication = {
        '@Configuration + @EnableAutoConfiguration + @ComponentScan of this package and below.',
        'org/springframework/boot/autoconfigure/SpringBootApplication.html',
      },
      ConfigurationProperties = {
        'Binds properties under a prefix to this class. Register it with @EnableConfigurationProperties or '
          .. '@ConfigurationPropertiesScan.',
        'org/springframework/boot/context/properties/ConfigurationProperties.html',
      },
      EnableConfigurationProperties = {
        'Registers @ConfigurationProperties classes as beans.',
        'org/springframework/boot/context/properties/EnableConfigurationProperties.html',
      },
      ConfigurationPropertiesScan = {
        'Finds @ConfigurationProperties classes by package scanning.',
        'org/springframework/boot/context/properties/ConfigurationPropertiesScan.html',
      },
      ConditionalOnProperty = {
        'The bean exists only when a property has a value.',
        'org/springframework/boot/autoconfigure/condition/ConditionalOnProperty.html',
      },
      ConditionalOnMissingBean = {
        'The bean exists only when no other bean of the type does.',
        'org/springframework/boot/autoconfigure/condition/ConditionalOnMissingBean.html',
      },
      ConditionalOnClass = {
        'The bean exists only when a class is on the classpath.',
        'org/springframework/boot/autoconfigure/condition/ConditionalOnClass.html',
      },
      SpringBootTest = {
        'Starts the whole application context for a test.',
        'org/springframework/boot/test/context/SpringBootTest.html',
      },
      WebMvcTest = {
        'Test slice: only the MVC layer, with MockMvc. Mock the services.',
        'https://docs.spring.io/spring-boot/reference/testing/spring-boot-applications.html',
      },
      DataJpaTest = {
        'Test slice: only JPA, with an embedded database and rollback after each test.',
        'https://docs.spring.io/spring-boot/reference/testing/spring-boot-applications.html',
      },
      JsonTest = {
        'Test slice: only JSON mapping.',
        'https://docs.spring.io/spring-boot/reference/testing/spring-boot-applications.html',
      },
      MockitoBean = {
        'Replaces a bean in the test context with a Mockito mock.',
        'https://docs.spring.io/spring-framework/reference/testing/annotations/integration-spring/annotation-'
          .. 'mockitobean.html',
      },
      ServiceConnection = {
        'Connects a Testcontainers container to the app without properties.',
        'https://docs.spring.io/spring-boot/reference/testing/testcontainers.html',
      },
    },
  },
  {
    group = 'Spring Data',
    base = 'https://docs.spring.io/spring-data/jpa/docs/current/api/',
    package = 'org.springframework.data',
    docs = {
      Query = {
        'The query this repository method runs. JPQL by default, SQL with nativeQuery = true.',
        'org/springframework/data/jpa/repository/Query.html',
      },
      Modifying = {
        'Marks an @Query as UPDATE or DELETE. Needs @Transactional.',
        'org/springframework/data/jpa/repository/Modifying.html',
      },
      EntityGraph = {
        'Fetches the named attributes in the same query, to avoid N+1 selects.',
        'org/springframework/data/jpa/repository/EntityGraph.html',
      },
      Lock = { 'Lock mode for the query.', 'org/springframework/data/jpa/repository/Lock.html' },
      Param = {
        'Names a parameter for :name in @Query.',
        'https://docs.spring.io/spring-data/commons/docs/current/api/'
          .. 'org/springframework/data/repository/query/Param.html',
      },
      EnableJpaRepositories = {
        'Turns on JPA repositories. Spring Boot does it for you.',
        'org/springframework/data/jpa/repository/config/EnableJpaRepositories.html',
      },
      EnableJpaAuditing = {
        'Fills @CreatedDate, @LastModifiedDate, @CreatedBy and @LastModifiedBy.',
        'org/springframework/data/jpa/repository/config/EnableJpaAuditing.html',
      },
      CreatedDate = {
        'Set to the creation time by auditing.',
        'https://docs.spring.io/spring-data/jpa/reference/auditing.html',
      },
      LastModifiedDate = {
        'Set to the last change time by auditing.',
        'https://docs.spring.io/spring-data/jpa/reference/auditing.html',
      },
      CreatedBy = {
        'Set from AuditorAware on creation.',
        'https://docs.spring.io/spring-data/jpa/reference/auditing.html',
      },
      LastModifiedBy = {
        'Set from AuditorAware on every change.',
        'https://docs.spring.io/spring-data/jpa/reference/auditing.html',
      },
    },
  },
}
