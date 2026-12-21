local air = require("air")
local ui = air.ui

air.screen("climate", {
    view = function(ctx)
        return ui.column { ui.reading("co2", { size = "large" }), ui.reading("temperature") }
    end
})
