use std::sync::Arc;

use operit_host_api::{
    BluetoothBleCharacteristicAddress, BluetoothBleConnectRequest, BluetoothBleNotificationData,
    BluetoothBleServicesData, BluetoothBleSubscribeRequest, BluetoothBleWriteAndReadRequest,
    BluetoothBleWriteRequest, BluetoothBondedDevicesData, BluetoothClassicAcceptRequest,
    BluetoothClassicConnectRequest, BluetoothClassicListenRequest, BluetoothHost, BluetoothPayload,
    BluetoothReadData, BluetoothReadRequest, BluetoothScanRequest, BluetoothScanResultData,
    BluetoothSessionData, BluetoothStateData, BluetoothTransferData, HostError, HostResult,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

pub type AndroidBluetoothController = Arc<dyn for<'a> Fn(&'a str, Value) -> operit_host_api::HostOperationFuture<'a, Value> + Send + Sync>;

#[derive(Clone)]
pub struct AndroidBluetoothHost {
    controller: AndroidBluetoothController,
}

impl AndroidBluetoothHost {
    pub fn fromController(controller: AndroidBluetoothController) -> Self {
        Self { controller }
    }

    async fn execute<T>(&self, command: &str, params: Value) -> HostResult<T>
    where
        T: DeserializeOwned,
    {
        let value = (self.controller)(command, params).await?;
        serde_json::from_value(value).map_err(|error| {
            HostError::new(format!("Android Bluetooth response decode failed: {error}"))
        })
    }

    fn requestParams<T: serde::Serialize>(request: T) -> HostResult<Value> {
        serde_json::to_value(request).map_err(|error| {
            HostError::new(format!("Android Bluetooth request encode failed: {error}"))
        })
    }
}

#[operit_host_api::async_trait]
impl BluetoothHost for AndroidBluetoothHost {
    /// Declares whether this Host implements inbound classic Bluetooth sessions.
    fn supportsClassicListening(&self) -> bool { true }

    async fn requestBluetoothPermission(&self) -> HostResult<String> {
        self.execute("request_permission", json!({})).await
    }

    async fn bluetoothState(&self) -> HostResult<BluetoothStateData> {
        self.execute("state", json!({})).await
    }

    async fn requestEnableBluetooth(&self) -> HostResult<String> {
        self.execute("request_enable", json!({})).await
    }

    async fn listBluetoothBondedDevices(&self) -> HostResult<BluetoothBondedDevicesData> {
        self.execute("bonded_devices", json!({})).await
    }

    async fn scanBluetoothDevices(
        &self,
        request: BluetoothScanRequest,
    ) -> HostResult<BluetoothScanResultData> {
        self.execute("scan", Self::requestParams(request)?).await
    }

    async fn bluetoothConnect(
        &self,
        request: BluetoothClassicConnectRequest,
    ) -> HostResult<BluetoothSessionData> {
        self.execute("classic_connect", Self::requestParams(request)?).await
    }

    async fn bluetoothListen(
        &self,
        request: BluetoothClassicListenRequest,
    ) -> HostResult<BluetoothSessionData> {
        self.execute("classic_listen", Self::requestParams(request)?).await
    }

    async fn bluetoothAccept(
        &self,
        request: BluetoothClassicAcceptRequest,
    ) -> HostResult<BluetoothSessionData> {
        self.execute("classic_accept", Self::requestParams(request)?).await
    }

    async fn bluetoothSend(
        &self,
        sessionId: &str,
        payload: BluetoothPayload,
    ) -> HostResult<BluetoothTransferData> {
        self.execute(
            "classic_send",
            json!({
                "sessionId": sessionId,
                "text": payload.text,
                "dataBase64": payload.dataBase64,
            }),
        ).await
    }

    async fn bluetoothRead(&self, request: BluetoothReadRequest) -> HostResult<BluetoothReadData> {
        self.execute("classic_read", Self::requestParams(request)?).await
    }

    async fn bluetoothSendAndRead(
        &self,
        sessionId: &str,
        payload: BluetoothPayload,
        read: BluetoothReadRequest,
    ) -> HostResult<BluetoothReadData> {
        self.execute(
            "classic_send_and_read",
            json!({
                "sessionId": sessionId,
                "text": payload.text,
                "dataBase64": payload.dataBase64,
                "maxBytes": read.maxBytes,
                "timeoutMs": read.timeoutMs,
            }),
        ).await
    }

    async fn bluetoothClose(&self, sessionId: &str) -> HostResult<String> {
        self.execute("close", json!({ "sessionId": sessionId })).await
    }

    async fn bluetoothBleConnect(
        &self,
        request: BluetoothBleConnectRequest,
    ) -> HostResult<BluetoothSessionData> {
        self.execute("ble_connect", Self::requestParams(request)?).await
    }

    async fn bluetoothBleDiscoverServices(
        &self,
        sessionId: &str,
        timeoutMs: i64,
    ) -> HostResult<BluetoothBleServicesData> {
        self.execute(
            "ble_discover_services",
            json!({
                "sessionId": sessionId,
                "timeoutMs": timeoutMs,
            }),
        ).await
    }

    async fn bluetoothBleReadCharacteristic(
        &self,
        address: BluetoothBleCharacteristicAddress,
    ) -> HostResult<BluetoothReadData> {
        self.execute("ble_read_characteristic", Self::requestParams(address)?).await
    }

    async fn bluetoothBleWriteCharacteristic(
        &self,
        request: BluetoothBleWriteRequest,
    ) -> HostResult<BluetoothTransferData> {
        self.execute("ble_write_characteristic", Self::requestParams(request)?).await
    }

    async fn bluetoothBleWriteAndReadCharacteristic(
        &self,
        request: BluetoothBleWriteAndReadRequest,
    ) -> HostResult<BluetoothReadData> {
        self.execute(
            "ble_write_and_read_characteristic",
            Self::requestParams(request)?,
        ).await
    }

    async fn bluetoothBleSubscribeCharacteristic(
        &self,
        request: BluetoothBleSubscribeRequest,
    ) -> HostResult<BluetoothTransferData> {
        self.execute(
            "ble_subscribe_characteristic",
            Self::requestParams(request)?,
        ).await
    }

    async fn bluetoothBleReadNotifications(
        &self,
        sessionId: &str,
        limit: i64,
    ) -> HostResult<BluetoothBleNotificationData> {
        self.execute(
            "ble_read_notifications",
            json!({
                "sessionId": sessionId,
                "limit": limit,
            }),
        ).await
    }
}
