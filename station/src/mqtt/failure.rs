use rumqttc::{mqttbytes, ConnectReturnCode, ConnectionError, StateError};
use std::io::ErrorKind;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Failure {
    TcpRefused,
    ConnectTimeout,
    AuthRejected,
    PubackTimeout,
    ConnectionLost,
    BrokerRejected,
    SubackTimeout,
    ProtocolError,
    RequestFailed,
}

impl From<ConnectionError> for Failure {
    fn from(error: ConnectionError) -> Self {
        match error {
            ConnectionError::Io(error) if error.kind() == ErrorKind::ConnectionRefused => {
                Self::TcpRefused
            }
            ConnectionError::Io(error) if error.kind() == ErrorKind::TimedOut => {
                Self::ConnectTimeout
            }
            ConnectionError::NetworkTimeout => Self::ConnectTimeout,
            ConnectionError::ConnectionRefused(
                ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
            ) => Self::AuthRejected,
            ConnectionError::ConnectionRefused(_) => Self::BrokerRejected,
            ConnectionError::NotConnAck(_)
            | ConnectionError::MqttState(StateError::Unsolicited(_) | StateError::WrongPacket) => {
                Self::ProtocolError
            }
            ConnectionError::MqttState(StateError::Deserialization(error))
                if !matches!(error, mqttbytes::Error::Io(_)) =>
            {
                Self::ProtocolError
            }
            _ => Self::ConnectionLost,
        }
    }
}
