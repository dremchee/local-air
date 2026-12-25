//! Optional Home Assistant adapter. Plain MQTT uses only the sensor keys.
use super::{Link, LIGHT_KEY, LIGHT_UNIT, ORDER};
use air_sensors::HomeAssistant;
use serde_json::{json, Value};
pub(super) const BIRTH: &str = "homeassistant/status";
impl Link {
    pub(super) fn discovery(&self) -> impl Iterator<Item = (String, Value)> + '_ {
        let light = self.physical.then_some((
            LIGHT_KEY,
            HomeAssistant {
                name: "Illuminance",
                device_class: LIGHT_KEY,
                unit: LIGHT_UNIT,
            },
        ));
        ORDER
            .into_iter()
            .map(|s| (s.key(), s.home_assistant()))
            .chain(light)
            .map(|(key, ha)| self.config(key, ha))
    }

    fn config(&self, key: &str, ha: HomeAssistant) -> (String, Value) {
        let (name, class, unit) = (ha.name, ha.device_class, ha.unit);
        let root = self.root();
        let id = &self.id;
        let topic = format!("homeassistant/sensor/{id}/{key}/config");
        let (device, model) = if self.physical {
            (format!("Qingping CGS1 ({id})"), "CGS1")
        } else {
            (format!("Qingping CGS1 Simulator ({id})"), "CGS1 simulation")
        };
        let body = json!({
            "name":name, "unique_id":format!("{id}_{key}"),
            "device": {"identifiers":[id],"name":device,
                       "manufacturer":"local-air","model":model},
            "state_topic":format!("{root}/{key}/state"),
            "value_template":"{{ value_json.value }}",
            "device_class":class, "state_class":"measurement", "unit_of_measurement":unit,
            "availability_mode":"all",
            "availability":[{"topic":format!("{root}/availability")},
                            {"topic":format!("{root}/{key}/availability")}],
            "expire_after":10
        });
        (topic, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn discovery_is_stable_for_one_simulated_device_and_five_distinct_entities() {
        let link = Link::new(1883, "office", true).unwrap();
        let mut ids = HashSet::new();
        // Home Assistant keeps entities by these values: never change them.
        let expected = [
            ("co2", "CO₂", "carbon_dioxide", "ppm"),
            ("pm25", "PM2.5", "pm25", "μg/m³"),
            ("temperature", "Temperature", "temperature", "°C"),
            ("humidity", "Humidity", "humidity", "%"),
            ("tvoc", "TVOC", "volatile_organic_compounds_parts", "ppb"),
        ];
        for (i, (key, name, class, unit)) in expected.iter().enumerate() {
            assert_eq!(super::super::KEYS[i], *key);
            let (topic, config) = link.discovery().nth(i).unwrap();
            assert_eq!(
                topic,
                format!("homeassistant/sensor/local_air_sim_office/{key}/config")
            );
            assert_eq!(config["device"]["identifiers"][0], "local_air_sim_office");
            assert_eq!(config["name"], *name);
            assert_eq!(config["device_class"], *class);
            assert_eq!(config["unit_of_measurement"], *unit);
            assert!(ids.insert(config["unique_id"].as_str().unwrap().to_owned()));
            assert_eq!(config["availability_mode"], "all");
            assert_eq!(config["availability"].as_array().unwrap().len(), 2);
            assert_eq!(
                config["state_topic"],
                format!("{}/{key}/state", link.root())
            );
            assert_eq!(
                config,
                Link::new(1883, "office", true)
                    .unwrap()
                    .discovery()
                    .nth(i)
                    .unwrap()
                    .1
            );
        }
    }
}
