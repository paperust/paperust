//! The ADC calibration of ESP-IDF (ESP32-C3).

use esp_idf_svc::hal::adc::AdcChannel;
use esp_idf_svc::hal::adc::oneshot::config::AdcChannelConfig;
use esp_idf_svc::hal::gpio::ADCPin;
use esp_idf_svc::sys::{self, EspError, esp};

/// Whether the curve-fitting calibration of `pin`'s ADC channel builds with `config`'s
/// attenuation and resolution, as `AdcChannelDriver::new` builds it for `Calibration::Curve`
/// (the error is the same: no calibration in eFuse). The scheme is deleted again, so the pin
/// can then go to one channel driver, calibrated or not.
pub fn curve_calibration<P: ADCPin>(_pin: &P, config: &AdcChannelConfig) -> Result<(), EspError> {
    let calibration = sys::adc_cali_curve_fitting_config_t {
        unit_id: P::AdcChannel::unit(),
        chan: P::AdcChannel::channel(),
        atten: config.attenuation,
        bitwidth: config.resolution.into(),
    };
    let mut handle: sys::adc_cali_handle_t = std::ptr::null_mut();
    // SAFETY: both pointers are to locals that live through the call, which copies the
    // configuration and writes the handle.
    esp!(unsafe { sys::adc_cali_create_scheme_curve_fitting(&calibration, &mut handle) })?;
    // SAFETY: `handle` is the scheme just created, deleted once.
    esp!(unsafe { sys::adc_cali_delete_scheme_curve_fitting(handle) })
}
