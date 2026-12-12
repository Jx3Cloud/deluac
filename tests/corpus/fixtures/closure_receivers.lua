function Attach(target, factory)
  local pane = factory()
  pane.poll = function() return 7 end
  target.activate = function() return 9 end
  target:load()
end

function AttachCaptured(target, factory, seed)
  local pane = factory()
  pane.poll = function() return seed end
  target.activate = function() return seed + 1 end
  target:load()
end

function AttachDirect(target, factory)
  factory().poll = function() return 7 end
  target.activate = function() return 9 end
  target:load()
end
