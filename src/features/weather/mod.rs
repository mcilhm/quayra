//! Current weather as Quayra shows it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub celsius: f64,
    pub sky: Sky,
    pub is_day: bool,
}

impl Sky {
    /// From the weather codes of the World Meteorological Organization.
    pub fn from_code(code: u32) -> Self {
        match code {
            0 | 1 => Self::Clear,
            45 | 48 => Self::Fog,
            51..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95.. => Self::Storm,
            _ => Self::Cloudy,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "Cerah",
            Self::Cloudy => "Berawan",
            Self::Fog => "Berkabut",
            Self::Rain => "Hujan",
            Self::Snow => "Salju",
            Self::Storm => "Badai petir",
        }
    }
}

impl Weather {
    pub fn temperature(&self) -> String {
        format!("{}°", self.celsius.round() as i32)
    }
}

/// Coordinates are rounded to about ten kilometers: enough for the weather, and it does not
/// tell the service where exactly the computer is.
pub fn request_url(latitude: f64, longitude: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude:.1}&longitude={longitude:.1}\
         &current=temperature_2m,weather_code,is_day"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_labels_and_the_request_hides_the_exact_place() {
        assert_eq!(Sky::from_code(0).label(), "Cerah");
        assert_eq!(Sky::from_code(3), Sky::Cloudy);
        assert_eq!(Sky::from_code(61), Sky::Rain);
        assert_eq!(Sky::from_code(96), Sky::Storm);
        let url = request_url(-6.175_44, 106.827_22);
        assert!(url.contains("latitude=-6.2&longitude=106.8&"));
        assert!(!url.contains("6.17"));
    }
}
