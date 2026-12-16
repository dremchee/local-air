import QtQuick 2.9
import QtTest 1.2
import "Endpoint.js" as Endpoint

TestCase {
    name: "LocalAir"

    function readJson(path) {
        var request = new XMLHttpRequest()
        request.open("GET", Endpoint.url.replace("/v1/state", "/v1/" + path))
        request.send()
        // Qt may leave a failed loopback request pending during shutdown.
        var deadline = Date.now() + 750
        while (request.readyState !== XMLHttpRequest.DONE) {
            if (Date.now() >= deadline) {
                request.abort()
                return null
            }
            wait(10)
        }
        if (request.status === 0)
            return null
        compare(request.status, 200)
        var snapshot = JSON.parse(request.responseText)
        compare(snapshot.version, 1)
        compare(snapshot.simulated, true)
        return snapshot
    }

    function readState() {
        var snapshot = readJson("state")
        if (snapshot === null)
            return null
        compare(snapshot.scenario, "faults")
        compare(Object.keys(snapshot.sensors).length, 5)
        return snapshot.sensors
    }

    function test_readingsAndDisconnection() {
        var config = readJson("settings").settings
        compare(config.scenario, "faults")
        compare(config.speed, 5)
        var day = readJson("history/24h")
        compare(day.sensors.co2.length, 96)
        compare(day.sensors.co2[88], null)
        compare(day.sensors.co2[95], 747)
        compare(day.sensors.pm25[94], null)
        verify(day.sensors.pm25[95] > 0)
        var month = readJson("history/30d")
        compare(month.sensors.co2.length, 30)
        compare(month.sensors.co2[29].min, 747)
        var states = []
        var end = Date.now() + 9000
        while (Date.now() < end) {
            var sensors = readState()
            if (!sensors) {
                verify(readState() === null)
                compare(states.join(","), "collecting,stale,abnormal,collecting")
                return
            }
            var co2 = sensors.co2
            if (states[states.length - 1] !== co2.status)
                states.push(co2.status)
            if (co2.status === "collecting")
                compare(co2.value, 747)
            else {
                compare(co2.value, null)
                compare(co2.raw, null)
                compare(co2.error, "crc")
            }
            compare(sensors.temperature.unit, "°C")
            compare(sensors.humidity.sampled_ms, sensors.temperature.sampled_ms)
            verify(sensors.tvoc.value > 0)
            if (sensors.pm25.status === "disabled")
                compare(sensors.pm25.value, null)
            wait(40)
        }
        fail("The service did not stop")
    }
}
