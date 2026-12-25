import Flutter
import UIKit
import UniformTypeIdentifiers

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
  private static let channelName = "dev.day0.mobile/platform"
  private static let maxBackupBytes = 50 * 1024 * 1024
  private static let shareCacheMaxAge: TimeInterval = 3600

  private var platformChannel: FlutterMethodChannel?
  private var pendingPickResult: FlutterResult?
  private var isPresentingModal = false

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    DispatchQueue.global(qos: .utility).async { [weak self] in
      self?.pruneStaleShareCache()
    }
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "Day0PlatformChannel") {
      let channel = FlutterMethodChannel(
        name: AppDelegate.channelName,
        binaryMessenger: registrar.messenger()
      )
      channel.setMethodCallHandler { [weak self] call, result in
        self?.handleMethodCall(call, result: result)
      }
      self.platformChannel = channel
    }
  }

  private func handleMethodCall(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    switch call.method {
    case "getAppVersion":
      handleGetAppVersion(result)
    case "openUrl":
      handleOpenUrl(call.arguments, result: result)
    case "exportBackupFile":
      handleShareOrExportFile(call.arguments, isShare: false, result: result)
    case "shareBackupFile":
      handleShareOrExportFile(call.arguments, isShare: true, result: result)
    case "pickBackupFile":
      handlePickBackupFile(result: result)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func handleGetAppVersion(_ result: @escaping FlutterResult) {
    let version = (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)?
      .trimmingCharacters(in: .whitespacesAndNewlines)
    result((version?.isEmpty == false) ? version! : "1.1.0")
  }

  private func handleOpenUrl(_ arguments: Any?, result: @escaping FlutterResult) {
    guard
      let args = arguments as? [String: Any],
      let rawUrl = args["url"] as? String
    else {
      result(false)
      return
    }
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    guard
      let url = URL(string: trimmed),
      let scheme = url.scheme?.lowercased(),
      (scheme == "https" || scheme == "http"),
      let host = url.host,
      !host.isEmpty
    else {
      result(false)
      return
    }
    DispatchQueue.main.async {
      UIApplication.shared.open(url, options: [:]) { opened in
        result(opened)
      }
    }
  }

  private func canPresent(on presenter: UIViewController) -> Bool {
    return !isPresentingModal
      && !presenter.isBeingPresented
      && !presenter.isBeingDismissed
      && presenter.presentedViewController == nil
  }

  private func isPresenterAttachedToWindow(_ presenter: UIViewController) -> Bool {
    return presenter.viewIfLoaded?.window != nil
  }

  private func pruneStaleShareCache() {
    let fm = FileManager.default
    let shareRoot = fm.temporaryDirectory
      .appendingPathComponent("day0-share", isDirectory: true)
    guard let items = try? fm.contentsOfDirectory(
      at: shareRoot,
      includingPropertiesForKeys: [.contentModificationDateKey, .creationDateKey],
      options: []
    ) else {
      return
    }
    let cutoff = Date().addingTimeInterval(-AppDelegate.shareCacheMaxAge)
    for item in items {
      let values = try? item.resourceValues(forKeys: [.contentModificationDateKey, .creationDateKey])
      let ts = values?.contentModificationDate ?? values?.creationDate
      if let ts = ts, ts < cutoff {
        try? fm.removeItem(at: item)
      }
    }
  }

  private func handleShareOrExportFile(
    _ arguments: Any?,
    isShare: Bool,
    result: @escaping FlutterResult
  ) {
    guard let args = arguments as? [String: Any] else {
      result(false)
      return
    }
    let safeName = sanitizeFilename(
      args["filename"] as? String,
      fallback: "day0-backup.day0backup"
    )
    let content = (args["content"] as? String) ?? ""
    let writeErrorCode = isShare ? "SHARE_WRITE_FAILED" : "EXPORT_WRITE_FAILED"

    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      guard let self = self else {
        DispatchQueue.main.async { result(false) }
        return
      }
      self.pruneStaleShareCache()
      let fm = FileManager.default
      let shareRoot = fm.temporaryDirectory
        .appendingPathComponent("day0-share", isDirectory: true)
      let callDir = shareRoot.appendingPathComponent(UUID().uuidString, isDirectory: true)
      let fileUrl = callDir.appendingPathComponent(safeName)
      let callDirPath = callDir.standardizedFileURL.path
      let expectedPrefix = callDirPath.hasSuffix("/") ? callDirPath : callDirPath + "/"
      guard fileUrl.standardizedFileURL.path.hasPrefix(expectedPrefix) else {
        DispatchQueue.main.async {
          result(
            FlutterError(
              code: writeErrorCode,
              message: "Invalid share filename",
              details: nil
            )
          )
        }
        return
      }
      do {
        try fm.createDirectory(
          at: callDir,
          withIntermediateDirectories: true,
          attributes: nil
        )
        try Data(content.utf8).write(to: fileUrl, options: [.atomic])
      } catch {
        try? fm.removeItem(at: callDir)
        DispatchQueue.main.async {
          result(
            FlutterError(
              code: writeErrorCode,
              message: error.localizedDescription,
              details: nil
            )
          )
        }
        return
      }

      DispatchQueue.main.async { [weak self] in
        guard let self = self else {
          try? FileManager.default.removeItem(at: callDir)
          result(false)
          return
        }
        guard
          let presenter = self.rootViewController(),
          self.isPresenterAttachedToWindow(presenter)
        else {
          try? FileManager.default.removeItem(at: callDir)
          result(
            FlutterError(
              code: "PRESENTATION_UNAVAILABLE",
              message: "Root view controller is not attached to an active window",
              details: nil
            )
          )
          return
        }
        guard self.canPresent(on: presenter) else {
          try? FileManager.default.removeItem(at: callDir)
          result(
            FlutterError(
              code: "BUSY",
              message: "Another presentation is already in progress",
              details: nil
            )
          )
          return
        }
        let activityVC = UIActivityViewController(
          activityItems: [fileUrl],
          applicationActivities: nil
        )
        if let popover = activityVC.popoverPresentationController {
          popover.sourceView = presenter.view
          popover.sourceRect = CGRect(
            x: presenter.view.bounds.midX,
            y: presenter.view.bounds.midY,
            width: 1,
            height: 1
          )
          popover.permittedArrowDirections = []
        }

        var settled = false
        self.isPresentingModal = true
        activityVC.completionWithItemsHandler = { [weak self] _, completed, _, error in
          self?.isPresentingModal = false
          try? FileManager.default.removeItem(at: callDir)
          guard !settled else { return }
          settled = true
          if error != nil {
            result(false)
          } else {
            result(completed)
          }
        }
        presenter.present(activityVC, animated: true, completion: nil)
        if presenter.presentedViewController == nil && !activityVC.isBeingPresented {
          self.isPresentingModal = false
          try? FileManager.default.removeItem(at: callDir)
          if !settled {
            settled = true
            result(
              FlutterError(
                code: "PRESENTATION_UNAVAILABLE",
                message: "Unable to present activity view controller",
                details: nil
              )
            )
          }
        }
      }
    }
  }

  private func handlePickBackupFile(result: @escaping FlutterResult) {
    DispatchQueue.main.async { [weak self] in
      guard let self = self else {
        result(nil)
        return
      }
      if self.pendingPickResult != nil {
        result(
          FlutterError(
            code: "BUSY",
            message: "Another file picker is already active",
            details: nil
          )
        )
        return
      }
      guard
        let presenter = self.rootViewController(),
        self.isPresenterAttachedToWindow(presenter)
      else {
        result(
          FlutterError(
            code: "PRESENTATION_UNAVAILABLE",
            message: "Root view controller is not attached to an active window",
            details: nil
          )
        )
        return
      }
      guard self.canPresent(on: presenter) else {
        self.pendingPickResult = nil
        result(
          FlutterError(
            code: "BUSY",
            message: "Another presentation is already in progress",
            details: nil
          )
        )
        return
      }

      let picker: UIDocumentPickerViewController
      if #available(iOS 14.0, *) {
        picker = UIDocumentPickerViewController(
          forOpeningContentTypes: [UTType.item, UTType.data],
          asCopy: false
        )
      } else {
        picker = UIDocumentPickerViewController(
          documentTypes: ["public.item", "public.data"],
          in: .open
        )
      }
      picker.allowsMultipleSelection = false
      picker.delegate = self
      picker.presentationController?.delegate = self
      self.isPresentingModal = true
      self.pendingPickResult = result
      presenter.present(picker, animated: true, completion: nil)
      if presenter.presentedViewController == nil && !picker.isBeingPresented {
        self.isPresentingModal = false
        self.pendingPickResult = nil
        result(
          FlutterError(
            code: "PRESENTATION_UNAVAILABLE",
            message: "Unable to present document picker",
            details: nil
          )
        )
      }
    }
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    isPresentingModal = false
    let res = pendingPickResult
    pendingPickResult = nil
    guard let callback = res else { return }
    guard let url = urls.first else {
      callback(nil)
      return
    }

    DispatchQueue.global(qos: .userInitiated).async {
      let didStart = url.startAccessingSecurityScopedResource()
      defer {
        if didStart {
          url.stopAccessingSecurityScopedResource()
        }
      }
      var coordError: NSError?
      var handled = false
      let coordinator = NSFileCoordinator()
      coordinator.coordinate(readingItemAt: url, options: [], error: &coordError) { coordinatedURL in
        handled = true
        do {
          let values = try coordinatedURL.resourceValues(forKeys: [.fileSizeKey, .nameKey])
          if let fileSize = values.fileSize, fileSize > AppDelegate.maxBackupBytes {
            DispatchQueue.main.async {
              callback(
                FlutterError(
                  code: "TOO_LARGE",
                  message: "Backup file exceeds 50 MB limit",
                  details: nil
                )
              )
            }
            return
          }

          let handle = try FileHandle(forReadingFrom: coordinatedURL)
          defer { try? handle.close() }
          var data = Data()
          let chunkSize = 64 * 1024
          while true {
            let chunk: Data
            if #available(iOS 13.4, *) {
              chunk = (try handle.read(upToCount: chunkSize)) ?? Data()
            } else {
              chunk = handle.readData(ofLength: chunkSize)
            }
            if chunk.isEmpty { break }
            if data.count + chunk.count > AppDelegate.maxBackupBytes {
              DispatchQueue.main.async {
                callback(
                  FlutterError(
                    code: "TOO_LARGE",
                    message: "Backup file exceeds 50 MB limit",
                    details: nil
                  )
                )
              }
              return
            }
            data.append(chunk)
          }

          guard let text = String(data: data, encoding: .utf8) else {
            DispatchQueue.main.async {
              callback(
                FlutterError(
                  code: "INVALID_UTF8",
                  message: "Selected file is not valid UTF-8 text",
                  details: nil
                )
              )
            }
            return
          }

          let resolvedName = values.name ?? coordinatedURL.lastPathComponent
          DispatchQueue.main.async {
            callback([
              "name": resolvedName,
              "content": text,
            ])
          }
        } catch {
          DispatchQueue.main.async {
            callback(
              FlutterError(
                code: "PICK_READ_FAILED",
                message: error.localizedDescription,
                details: nil
              )
            )
          }
        }
      }

      if let err = coordError {
        if !handled {
          DispatchQueue.main.async {
            callback(
              FlutterError(
                code: "PICK_READ_FAILED",
                message: err.localizedDescription,
                details: nil
              )
            )
          }
        }
      } else if !handled {
        DispatchQueue.main.async {
          callback(
            FlutterError(
              code: "PICK_READ_FAILED",
              message: "Unable to coordinate file access",
              details: nil
            )
          )
        }
      }
    }
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    isPresentingModal = false
    let res = pendingPickResult
    pendingPickResult = nil
    res?(nil)
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    isPresentingModal = false
    if let res = pendingPickResult {
      pendingPickResult = nil
      res(nil)
    }
  }

  private func rootViewController() -> UIViewController? {
    let windowScenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    let activeScene = windowScenes.first { $0.activationState == .foregroundActive }
      ?? windowScenes.first { $0.activationState == .foregroundInactive }
      ?? windowScenes.first
    return activeScene?.windows.first(where: { $0.isKeyWindow })?.rootViewController
      ?? activeScene?.windows.first?.rootViewController
      ?? self.window?.rootViewController
  }

  private func sanitizeFilename(_ raw: String?, fallback: String) -> String {
    let forbidden = CharacterSet(charactersIn: "\\/:*?\"<>|").union(.controlCharacters)
    var cleaned = (raw ?? "").unicodeScalars.map { forbidden.contains($0) ? "_" : String($0) }.joined()
    while true {
      var next = cleaned.trimmingCharacters(in: .whitespacesAndNewlines)
      while next.hasPrefix(".") {
        next.removeFirst()
      }
      next = next.trimmingCharacters(in: .whitespacesAndNewlines)
      if next == cleaned { break }
      cleaned = next
    }
    if cleaned.isEmpty || cleaned == "." || cleaned == ".." {
      return fallback
    }
    let bounded = String(cleaned.prefix(128)).trimmingCharacters(in: .whitespacesAndNewlines)
    if bounded.isEmpty || bounded == "." || bounded == ".." {
      return fallback
    }
    return bounded
  }
}
