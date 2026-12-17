import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  override func scene(
    _ scene: UIScene,
    willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    AppleRuntimeChannel.dataRescueRequested = connectionOptions.shortcutItem?.type == "app.operit.data-rescue"
    super.scene(scene, willConnectTo: session, options: connectionOptions)
    AppleIncomingFileChannel.receive(connectionOptions.urlContexts.filter { $0.url.isFileURL }.map(\.url))
    if let controller = window?.rootViewController as? FlutterViewController {
      AppleSnapshotImportInputChannel.register(
        binaryMessenger: controller.binaryMessenger,
        presenter: controller
      )
    }
  }

  /// Imports files opened from Files, Mail, and other document providers while running.
  override func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
    let files = URLContexts.filter { $0.url.isFileURL }
    AppleIncomingFileChannel.receive(files.map(\.url))
    let other = URLContexts.subtracting(files)
    if !other.isEmpty { super.scene(scene, openURLContexts: other) }
  }

  /// Delivers files committed by the share extension while the main app was inactive.
  override func sceneDidBecomeActive(_ scene: UIScene) {
    super.sceneDidBecomeActive(scene)
    AppleIncomingFileChannel.refresh()
  }

  /// Makes a warm shortcut explicit instead of silently routing the running business UI.
  override func windowScene(
    _ windowScene: UIWindowScene,
    performActionFor shortcutItem: UIApplicationShortcutItem,
    completionHandler: @escaping (Bool) -> Void
  ) {
    guard shortcutItem.type == "app.operit.data-rescue" else {
      completionHandler(false)
      return
    }
    let alert = UIAlertController(
      title: NSLocalizedString("data_rescue.title", value: "Data Rescue", comment: "Data Rescue quick action alert title"),
      message: NSLocalizedString("data_rescue.reopen_message", value: "Quit Operit completely, then reopen Data Rescue from the Home Screen quick action.", comment: "Instructions when Data Rescue is requested while Operit is still running"),
      preferredStyle: .alert
    )
    alert.addAction(UIAlertAction(title: NSLocalizedString("data_rescue.acknowledge", value: "OK", comment: "Dismiss the Data Rescue alert"), style: .default))
    window?.rootViewController?.present(alert, animated: true)
    completionHandler(true)
  }
}
