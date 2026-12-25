-- Job part: the tables shared by the jobs facade (job/jobs.lua) and its parts: the facade's own table, the job kinds registry
-- and the one transient flag (state.starting_auto). Requires nothing, so parts can reach the facade's fields at call time.
return {
  facade = {},
  kinds = {},
  state = {}, -- starting_auto, starting_itself: nil outside jobs.start (see jobs_policy.by_build_order, by_itself)
}
