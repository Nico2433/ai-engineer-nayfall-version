-- How an ore is mined by hand, where no outpost can be (words/: templates that offer it).
-- (`drill`: the item to put down, where one is known.)
return function(drill)
  return "; by hand instead: place (item " .. (drill or "a drill that mines it") .. ", on the patch, output = \"chest\"), " ..
    "one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"
end
