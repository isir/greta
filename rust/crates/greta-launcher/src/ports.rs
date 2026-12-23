//! The single-instance check the scripts lack: refuse to start while something already listens on a broker port.

/// Ports of the embedded broker: STOMP and OpenWire (also the `ActiveMQ Broker` of the MODIFF_VQ config).
pub const BROKER_PORTS: [u16; 2] = [61613, 61616];

/// Why the launcher refuses to start.
pub fn refusal(busy: &[u16]) -> String {
    let ports: Vec<String> = busy.iter().map(u16::to_string).collect();
    format!(
        "Port {} already in use: another Greta (or another program) is running.\n\
         Only one Greta at a time (BUILD.md): stop it first.\n",
        ports.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_names_the_ports_and_the_rule() {
        assert_eq!(
            refusal(&[61613, 61616]),
            "Port 61613, 61616 already in use: another Greta (or another program) is running.\n\
             Only one Greta at a time (BUILD.md): stop it first.\n"
        );
    }
}
