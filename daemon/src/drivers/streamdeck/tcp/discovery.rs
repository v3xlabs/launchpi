use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent};
use tracing::info;

use crate::{
    drivers::streamdeck::model::{ELGATO_VENDOR_ID, STREAM_DECK_STUDIO_PRODUCT_ID},
    state::AppState,
    surfaces::managed::DiscoveredNetworkSurface,
};

const NETWORK_DOCK_DEVICE_TYPE: u16 = 215;
pub fn start_discovery(state: AppState) -> Result<(), mdns_sd::Error> {
    let daemon = ServiceDaemon::new()?;
    let receiver = daemon.browse("_elg._tcp.local.")?;

    std::thread::spawn(move || {
        let _daemon = daemon;

        while let Ok(event) = receiver.recv() {
            match event {
                ServiceEvent::ServiceResolved(service) => {
                    if let Some(surface) = discovered_surface(&service) {
                        info!(
                            name = surface.name,
                            host = surface.host,
                            "discovered Stream Deck"
                        );
                        state.surfaces.upsert_discovered(surface);
                    }
                }
                ServiceEvent::ServiceRemoved(_, discovery_id) => {
                    state.surfaces.remove_discovered(&discovery_id);
                }
                _ => {}
            }
        }
    });

    Ok(())
}
fn discovered_surface(service: &ResolvedService) -> Option<DiscoveredNetworkSurface> {
    if service
        .get_property_val_str("dt")
        .and_then(parse_device_id)
        .is_some_and(|device_type| device_type == NETWORK_DOCK_DEVICE_TYPE)
    {
        return discovered_network_dock(service);
    }

    let vendor_id = parse_device_id(service.get_property_val_str("vid")?)?;
    let product_id = parse_device_id(service.get_property_val_str("pid")?)?;
    let host = service.get_addresses().iter().next()?.to_string();

    if vendor_id != ELGATO_VENDOR_ID || product_id != STREAM_DECK_STUDIO_PRODUCT_ID {
        return None;
    }

    Some(DiscoveredNetworkSurface {
        discovery_id: service.get_fullname().to_string(),
        name: service.get_fullname().to_string(),
        host,
        port: service.get_port(),
        serial_number: service.get_property_val_str("sn").map(str::to_string),
        model: "Stream Deck Studio".to_string(),
    })
}

fn discovered_network_dock(service: &ResolvedService) -> Option<DiscoveredNetworkSurface> {
    let host = service.get_addresses().iter().next()?.to_string();

    Some(DiscoveredNetworkSurface {
        discovery_id: service.get_fullname().to_string(),
        name: service.get_fullname().to_string(),
        host,
        port: service.get_port(),
        serial_number: service.get_property_val_str("sn").map(str::to_string),
        model: "Stream Deck Network Dock".to_string(),
    })
}

fn parse_device_id(value: &str) -> Option<u16> {
    let value = value.trim();

    match value.strip_prefix("0x") {
        Some(hexadecimal_value) => u16::from_str_radix(hexadecimal_value, 16).ok(),
        None => value.parse().ok(),
    }
}
