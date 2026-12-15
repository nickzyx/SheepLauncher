// SPDX-License-Identifier: GPL-3.0-only
// Reads only the captured VM framebuffer. No host screen capture or input.
import Foundation
import Vision
import ImageIO

let data = FileHandle.standardInput.readDataToEndOfFile()
guard let src = CGImageSourceCreateWithData(data as CFData, nil),
      let frame = CGImageSourceCreateImageAtIndex(src, 0, nil) else { exit(1) }
let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.recognitionLanguages = ["en-US"]
request.usesLanguageCorrection = false
try VNImageRequestHandler(cgImage: frame, options: [:]).perform([request])
let words: [[Any]] = (request.results ?? []).compactMap { row in
    guard let best = row.topCandidates(1).first else { return nil }
    let rect = row.boundingBox
    return [best.string, Int(rect.midX * CGFloat(frame.width)), Int((1 - rect.midY) * CGFloat(frame.height))]
}
FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: words))
