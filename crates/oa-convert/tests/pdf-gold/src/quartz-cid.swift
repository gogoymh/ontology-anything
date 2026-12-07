// Draws lines of text with a named font into a PDF through Quartz (CGPDFContext).
// usage: quartz-cid out.pdf FontPostScriptName < lines.txt (see build.sh)
import Foundation
import CoreText
import CoreGraphics
let args = CommandLine.arguments
let url = URL(fileURLWithPath: args[1]) as CFURL
var box = CGRect(x: 0, y: 0, width: 595, height: 842)
let ctx = CGContext(url, mediaBox: &box, nil)!
ctx.beginPDFPage(nil)
let font = CTFontCreateWithName(args[2] as CFString, 12, nil)
var y: CGFloat = 780
while let line = readLine() {
    let attr = NSAttributedString(string: line, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
    let ctline = CTLineCreateWithAttributedString(attr)
    ctx.textPosition = CGPoint(x: 60, y: y)
    CTLineDraw(ctline, ctx)
    y -= 22
}
ctx.endPDFPage()
ctx.closePDF()
