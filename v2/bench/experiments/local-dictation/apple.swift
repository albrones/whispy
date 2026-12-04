// Transcribe WAV files with Apple's on-device SpeechTranscriber (macOS 26).
// Build: swiftc -O -parse-as-library apple.swift -o apple   (macOS 26, no Speech permission prompt)
// The model runs in the system service localspeechrecognition and the Neural Engine, not in this process.
// usage: apple <locale> <file.wav>...   prints: file \t seconds \t json text
import Foundation
import Speech
import AVFoundation

@main struct Main {
  static func main() async throws {
    let args = CommandLine.arguments
    let locale = Locale(identifier: args[1])
    func make() async throws -> SpeechTranscriber {
      let t = SpeechTranscriber(locale: locale, preset: .transcription)
      if let req = try await AssetInventory.assetInstallationRequest(supporting: [t]) {
        FileHandle.standardError.write("installing assets\n".data(using: .utf8)!)
        try await req.downloadAndInstall()
      }
      return t
    }
    let supported = await SpeechTranscriber.supportedLocales.map { $0.identifier(.bcp47) }
    FileHandle.standardError.write("supported fr: \(supported.filter { $0.hasPrefix("fr") })\n".data(using: .utf8)!)
    _ = try await make()
    for path in args.dropFirst(2) {
      let t = try await make()
      let analyzer = SpeechAnalyzer(modules: [t])
      let file = try AVAudioFile(forReading: URL(fileURLWithPath: path))
      let start = Date()
      async let collected: String = {
        var text = ""
        for try await r in t.results { text += String(r.text.characters) }
        return text
      }()
      if let last = try await analyzer.analyzeSequence(from: file) {
        try await analyzer.finalizeAndFinish(through: last)
      } else { await analyzer.cancelAndFinishNow() }
      let text = try await collected
      let secs = Date().timeIntervalSince(start)
      let json = String(data: try JSONSerialization.data(withJSONObject: [text], options: []), encoding: .utf8)!
      print("\(path)\t\(String(format: "%.3f", secs))s\t\(json.dropFirst().dropLast())")
    }
  }
}
