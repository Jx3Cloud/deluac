---@mod java-tools.tools.generate.templates.kinds templates of the plain and Spring kinds
---
---@brief [[
---The source of a new class, interface, enum, record, annotation, exception, controller,
---service, configuration, entity or repository.
---@brief ]]

local blocks = require('java-tools.tools.generate.templates.lines')
local util = require('java-tools.core.util')

local header, body, strip = blocks.header, blocks.body, blocks.strip

---@type table<string, fun(o: java-tools.generate.Opts): string[]>
return {
  class = function(o)
    return body(header(o), 'public class ' .. o.cls)
  end,

  interface = function(o)
    return body(header(o), 'public interface ' .. o.cls)
  end,

  enum = function(o)
    return body(header(o), 'public enum ' .. o.cls)
  end,

  record = function(o)
    local lines = header(o)
    table.insert(lines, 'public record ' .. o.cls .. '() {')
    table.insert(lines, '}')
    return lines
  end,

  annotation = function(o)
    local lines = header(o, {
      'java.lang.annotation.ElementType',
      'java.lang.annotation.Retention',
      'java.lang.annotation.RetentionPolicy',
      'java.lang.annotation.Target',
    })
    table.insert(lines, '@Target(ElementType.TYPE)')
    table.insert(lines, '@Retention(RetentionPolicy.RUNTIME)')
    return body(lines, 'public @interface ' .. o.cls)
  end,

  exception = function(o)
    return body(header(o), 'public class ' .. o.cls .. ' extends RuntimeException', {
      'public ' .. o.cls .. '(String message) {',
      '    super(message);',
      '}',
      '',
      'public ' .. o.cls .. '(String message, Throwable cause) {',
      '    super(message, cause);',
      '}',
    })
  end,

  controller = function(o)
    local imps = {
      'org.springframework.stereotype.Controller',
      'org.springframework.ui.Model',
      'org.springframework.web.bind.annotation.GetMapping',
      'org.springframework.web.bind.annotation.RequestMapping',
    }
    local base = strip(o.cls, { 'Controller' }):lower()

    if o.lombok then
      table.insert(imps, 'lombok.RequiredArgsConstructor')
    end

    local lines = header(o, imps)
    table.insert(lines, '@Controller')
    table.insert(lines, '@RequestMapping("/' .. base .. '")')

    if o.lombok then
      table.insert(lines, '@RequiredArgsConstructor')
    end

    return body(lines, 'public class ' .. o.cls, {
      '@GetMapping',
      'public String index(Model model) {',
      '    return "' .. base .. '/index";',
      '}',
    })
  end,

  ['rest-controller'] = function(o)
    local imps = {
      'org.springframework.web.bind.annotation.GetMapping',
      'org.springframework.web.bind.annotation.RequestMapping',
      'org.springframework.web.bind.annotation.RestController',
    }
    local base = strip(o.cls, { 'RestController', 'Controller', 'Resource', 'Api' }):lower()

    if o.lombok then
      table.insert(imps, 'lombok.RequiredArgsConstructor')
    end

    local lines = header(o, imps)
    table.insert(lines, '@RestController')
    table.insert(lines, '@RequestMapping("/api/' .. base .. '")')

    if o.lombok then
      table.insert(lines, '@RequiredArgsConstructor')
    end

    return body(lines, 'public class ' .. o.cls, {
      '@GetMapping',
      'public String list() {',
      '    return "";',
      '}',
    })
  end,

  service = function(o)
    local imps = { 'org.springframework.stereotype.Service' }

    if o.lombok then
      table.insert(imps, 'lombok.RequiredArgsConstructor')
    end

    local lines = header(o, imps)
    table.insert(lines, '@Service')

    if o.lombok then
      table.insert(lines, '@RequiredArgsConstructor')
    end

    return body(lines, 'public class ' .. o.cls)
  end,

  configuration = function(o)
    local lines = header(o, { 'org.springframework.context.annotation.Configuration' })
    table.insert(lines, '@Configuration')
    return body(lines, 'public class ' .. o.cls)
  end,

  entity = function(o)
    local p = o.persistence or 'jakarta'
    local imps = {
      p .. '.persistence.Entity',
      p .. '.persistence.GeneratedValue',
      p .. '.persistence.GenerationType',
      p .. '.persistence.Id',
      p .. '.persistence.Table',
    }

    if o.lombok then
      vim.list_extend(imps, { 'lombok.Getter', 'lombok.NoArgsConstructor', 'lombok.Setter' })
    end

    local lines = header(o, imps)
    table.insert(lines, '@Entity')
    table.insert(lines, '@Table(name = "' .. util.plural(util.snake(o.cls)) .. '")')

    local inner = {
      '@Id',
      '@GeneratedValue(strategy = GenerationType.IDENTITY)',
      'private Long id;',
    }

    if o.lombok then
      vim.list_extend(lines, { '@Getter', '@Setter', '@NoArgsConstructor' })
    else
      vim.list_extend(inner, {
        '',
        'public Long getId() {',
        '    return id;',
        '}',
        '',
        'public void setId(Long id) {',
        '    this.id = id;',
        '}',
      })
    end

    return body(lines, 'public class ' .. o.cls, inner)
  end,

  repository = function(o)
    local entity = o.subject or strip(o.cls, { 'Repository', 'Repo', 'Dao' })
    local lines = header(o, { 'org.springframework.data.jpa.repository.JpaRepository' })

    return body(
      lines,
      'public interface ' .. o.cls .. ' extends JpaRepository<' .. entity .. ', ' .. (o.id_type or 'Long') .. '>'
    )
  end,
}
