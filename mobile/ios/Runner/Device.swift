import Flutter
import Photos
import PhotosUI
import QuickLookThumbnailing
import UIKit
import UniformTypeIdentifiers

/// What only iOS can do. The other side is lib/device.dart.
final class Device: NSObject, UIDocumentPickerDelegate {
  private let channel: FlutterMethodChannel
  private let images = PHCachingImageManager()
  /// Counts the readings of the library. An older one stops when a new one starts.
  private var reading = 0
  private var pick: FlutterResult?
  /// The folder that the user has opened. iOS allows access until it is given back.
  private var folder: URL?

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "winanalyzer/device", binaryMessenger: messenger)
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result)
    }
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "access":
      result(name(of: PHPhotoLibrary.authorizationStatus(for: .readWrite)))
    case "requestAccess":
      PHPhotoLibrary.requestAuthorization(for: .readWrite) { status in
        DispatchQueue.main.async { result(self.name(of: status)) }
      }
    case "openSettings":
      if let settings = URL(string: UIApplication.openSettingsURLString) {
        UIApplication.shared.open(settings)
      }
      result(nil)
    case "changePhotos":
      guard let screen else { return result(nil) }
      PHPhotoLibrary.shared().presentLimitedLibraryPicker(from: screen) { _ in
        DispatchQueue.main.async { result(nil) }
      }
    case "readPhotos":
      reading += 1
      let number = reading
      DispatchQueue.global(qos: .userInitiated).async { self.readPhotos(number) }
      result(nil)
    case "deletePhotos":
      delete(call.arguments as? [String] ?? [], result)
    case "pickFolder":
      pickFolder(result)
    case "preview":
      preview(call.arguments as? [String: Any] ?? [:], result)
    case "forget":
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func name(of status: PHAuthorizationStatus) -> String {
    switch status {
    case .authorized: "granted"
    case .limited: "limited"
    case .notDetermined: "unknown"
    default: "denied"
    }
  }

  /// Where to show pages of the system.
  private var screen: UIViewController? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    var top = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController
    while let next = top?.presentedViewController { top = next }
    return top
  }

  // MARK: Photos

  /// Sends the library bit by bit, the newest photos first.
  private func readPhotos(_ number: Int) {
    let options = PHFetchOptions()
    options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
    options.includeAssetSourceTypes = [.typeUserLibrary]
    let assets = PHAsset.fetchAssets(with: options)
    var items: [[String: Any]] = []
    var unknown = 0
    var isCurrent = true

    func send(done: Bool) {
      let batch: [String: Any] = ["items": items, "unknown": unknown, "done": done]
      items = []
      // Waiting keeps a large library from piling up in memory.
      DispatchQueue.main.sync {
        isCurrent = self.reading == number
        if isCurrent { self.channel.invokeMethod("photos", arguments: batch) }
      }
    }

    for i in 0..<assets.count where isCurrent {
      autoreleasepool {
        let (item, isKnown) = describe(assets.object(at: i))
        items.append(item)
        if !isKnown { unknown += 1 }
      }
      if items.count == 250 { send(done: false) }
    }
    if isCurrent { send(done: true) }
  }

  /// The parts of a photo are the original, the edited version, the film of a live photo...
  private func describe(_ asset: PHAsset) -> ([String: Any], Bool) {
    let parts = PHAssetResource.assetResources(for: asset)
    let original = parts.first { $0.type == .photo || $0.type == .video } ?? parts.first
    let sizes = parts.compactMap(\.dataSize)
    let date = asset.creationDate
    let item: [String: Any] = [
      "asset": asset.localIdentifier,
      "name": original?.originalFilename ?? "",
      "group": group(of: asset),
      "year": date.map { String(Calendar.current.component(.year, from: $0)) } ?? "",
      "bytes": sizes.reduce(0, +),
      "modified": max(0, Int(date?.timeIntervalSince1970 ?? 0)),
    ]
    return (item, original?.dataSize != nil)
  }

  /// Names from `group` in lib/text.dart.
  private func group(of asset: PHAsset) -> String {
    let kinds = asset.mediaSubtypes
    if asset.mediaType == .video {
      return kinds.contains(.videoHighFrameRate) ? "slow" : "videos"
    }
    if kinds.contains(.photoScreenshot) { return "screenshots" }
    if kinds.contains(.photoLive) { return "live" }
    if kinds.contains(.photoPanorama) { return "panoramas" }
    return asset.representsBurst ? "bursts" : "photos"
  }

  private func delete(_ ids: [String], _ result: @escaping FlutterResult) {
    let assets = PHAsset.fetchAssets(withLocalIdentifiers: ids, options: nil)
    guard assets.count > 0 else { return result(false) }
    // iOS shows its own question. If the user says no, this ends without success.
    PHPhotoLibrary.shared().performChanges {
      PHAssetChangeRequest.deleteAssets(assets)
    } completionHandler: { success, _ in
      DispatchQueue.main.async { result(success) }
    }
  }

  // MARK: Previews

  private func preview(_ request: [String: Any], _ result: @escaping FlutterResult) {
    let pixels = request["pixels"] as? Int ?? 160
    let size = CGSize(width: pixels, height: pixels)
    let answer: (UIImage?) -> Void = { image in
      let data = image?.jpegData(compressionQuality: 0.85)
      let bytes = data.map { FlutterStandardTypedData(bytes: $0) }
      DispatchQueue.main.async { result(bytes) }
    }
    if let id = request["asset"] as? String {
      let found = PHAsset.fetchAssets(withLocalIdentifiers: [id], options: nil)
      guard let asset = found.firstObject else { return result(nil) }
      let options = PHImageRequestOptions()
      // Calls back exactly once.
      options.deliveryMode = .highQualityFormat
      options.resizeMode = .fast
      options.isNetworkAccessAllowed = true
      images.requestImage(
        for: asset, targetSize: size, contentMode: .aspectFit, options: options
      ) { image, _ in answer(image) }
    } else if let path = request["path"] as? String {
      let request = QLThumbnailGenerator.Request(
        fileAt: URL(fileURLWithPath: path), size: size, scale: 1, representationTypes: .thumbnail)
      QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { image, _ in
        answer(image?.uiImage)
      }
    } else {
      result(nil)
    }
  }

  // MARK: Folders

  private func pickFolder(_ result: @escaping FlutterResult) {
    guard let screen, pick == nil else { return result(nil) }
    pick = result
    let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
    picker.delegate = self
    screen.present(picker, animated: true)
  }

  func documentPicker(_ picker: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    if let url = urls.first {
      folder?.stopAccessingSecurityScopedResource()
      folder = url.startAccessingSecurityScopedResource() ? url : nil
    }
    pick?(urls.first?.path)
    pick = nil
  }

  func documentPickerWasCancelled(_ picker: UIDocumentPickerViewController) {
    pick?(nil)
    pick = nil
  }
}
