--** Cradle snapshot 0.10.2 **--
--** Metadata: **--
{}
,--** Project info: **--
{
    bundleIdentifier = "co.ggd.MattGarstkaSignatureDrums",
    companyName = "GGD",
    name = "Matt Garstka Signature Drums",
    version = "1.1.5.0"
}
,--** Script state: **--
{
    audio = {
        samplers = {
            sampler = {
                { articulationGains = { ["Kick - Hit - Right"] = 0 }, samplerName = "Kick R" },
                { articulationGains = { ["Kick - Hit - Left"] = 0 }, samplerName = "Kick L" },
                { articulationGains = { ["Snare - Cross Stick"] = 0, ["Snare - Flex 2"] = 0, ["Snare - Hit - Centre"] = 0 }, samplerName = "Snare" },
                { articulationGains = { ["Tom 1 - Hit"] = 0 }, samplerName = "Rack Tom 1" },
                { articulationGains = { ["Tom 2 - Hit"] = 0 }, samplerName = "Rack Tom 2" },
                { articulationGains = { ["Tom 4 - Hit"] = 0 }, samplerName = "Floor Tom 1" },
                { articulationGains = { ["Tom 5 - Hit"] = 0 }, samplerName = "Floor Tom 2" },
                {
                    articulationGains = {
                        ["Hats - Closed Edge"] = 0, ["Hats - Closed Tip"] = 0, ["Hats - Flex 1"] = 0,
                        ["Hats - Open 1"] = 0, ["Hats - Open 2"] = 0, ["Hats - Open 3"] = 0,
                        ["Hats - Pedal Chick"] = 0, ["Hats - Pedal Ching"] = 0,
                        ["Hats - Tight Edge"] = 0, ["Hats - Tight Tip"] = 0
                    },
                    samplerName = "Hats"
                },
                {
                    articulationGains = {
                        ["Ride - Bell"] = 0, ["Ride - Bow"] = 0, ["Ride - Choke"] = 0,
                        ["Ride - Crash"] = 0, ["Ride - Flex 1"] = 0
                    },
                    samplerName = "Ride"
                },
                { articulationGains = { ["Crash 2 (Left) - Choke"] = 0, ["Crash 2 (Left) - Crash"] = 0 }, samplerName = "Crash Left" },
                { articulationGains = { ["Crash 3 (Centre) - Choke"] = 0, ["Crash 3 (Centre) - Crash"] = 0 }, samplerName = "Crash Center" },
                { articulationGains = { ["Crash 4 (Right) - Choke"] = 0, ["Crash 4 (Right) - Crash"] = 0 }, samplerName = "Crash Right" },
                { articulationGains = { ["China 2 (Right) - Choke"] = 0, ["China 2 (Right) - Crash"] = 0 }, samplerName = "China" },
                { articulationGains = { ["Splash 1 (Left) - Choke"] = 0, ["Splash 1 (Left) - Crash"] = 0 }, samplerName = "Splash" },
                { articulationGains = { ["Stack - Crash Tight"] = 0 }, samplerName = "Stack" },
                { articulationGains = { ["FX 1 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Left" },
                { articulationGains = { ["FX 2 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Right" },
                { articulationGains = { ["Aux - Stick Click"] = 0 }, samplerName = "Stick Click" }
            }
        }
    },
    midiMapping = {
        ["Aux - Stick Click"] = { 33, -1 },
        ["China 2 (Right) - Choke"] = { 75, -1 },
        ["China 2 (Right) - Crash"] = { 74, -1 },
        ["Crash 2 (Left) - Choke"] = { 61, -1 },
        ["Crash 2 (Left) - Crash"] = { 60, -1 },
        ["Crash 3 (Centre) - Choke"] = { 63, -1 },
        ["Crash 3 (Centre) - Crash"] = { 62, -1 },
        ["Crash 4 (Right) - Choke"] = { 65, -1 },
        ["Crash 4 (Right) - Crash"] = { 64, -1 },
        ["FX 1 - Hit 2 (Short)"] = { 85, -1 },
        ["FX 2 - Hit 2 (Short)"] = { 87, -1 },
        ["Hats - Closed Edge"] = { 52, -1 },
        ["Hats - Closed Tip"] = { 51, 114 },
        ["Hats - Flex 1"] = { 113, -1 },
        ["Hats - Open 1"] = { 53, -1 },
        ["Hats - Open 2"] = { 54, -1 },
        ["Hats - Open 3"] = { 55, -1 },
        ["Hats - Pedal Chick"] = { 56, -1 },
        ["Hats - Pedal Ching"] = { 57, -1 },
        ["Hats - Tight Edge"] = { 50, -1 },
        ["Hats - Tight Tip"] = { 49, 112 },
        ["Kick - Hit - Left"] = { 35, -1 },
        ["Kick - Hit - Right"] = { 36, -1 },
        ["Ride - Bell"] = { 69, -1 },
        ["Ride - Bow"] = { 68, -1 },
        ["Ride - Choke"] = { 71, -1 },
        ["Ride - Crash"] = { 70, -1 },
        ["Ride - Flex 1"] = { 121, -1 },
        ["Snare - Cross Stick"] = { 37, -1 },
        ["Snare - Flex 2"] = { 41, -1 },
        ["Snare - Hit - Centre"] = { 38, -1 },
        ["Splash 1 (Left) - Choke"] = { 77, -1 },
        ["Splash 1 (Left) - Crash"] = { 76, -1 },
        ["Stack - Crash Tight"] = { 83, -1 },
        ["Tom 1 - Hit"] = { 42, -1 },
        ["Tom 2 - Hit"] = { 43, 44 },
        ["Tom 4 - Hit"] = { 45, 46 },
        ["Tom 5 - Hit"] = { 47, 48 }
    }
}
