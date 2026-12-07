"""Writes one PDF per predefined Unicode CMap with ReportLab's non-embedded CID fonts."""
import sys
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
out = sys.argv[1]
docs = {
    "ja": ("HeiseiMin-W3", ["研究報告の概要", "東京と大阪の売上を比べました。カタカナもひらがなも読めます。", "The total is 1,250 units."]),
    "zh": ("STSong-Light", ["季度报告摘要", "我们比较了北京和上海的销售数据。", "The total is 1,250 units."]),
    "ko": ("HYSMyeongJo-Medium", ["분기 보고서 요약", "서울과 부산의 판매 실적을 비교했습니다.", "The total is 1,250 units."]),
}
for key, (font, lines) in docs.items():
    pdfmetrics.registerFont(UnicodeCIDFont(font))
    c = canvas.Canvas(f"{out}/reportlab-cmap-{key}.pdf", invariant=1)
    c.setFont(font, 12)
    y = 780
    for line in lines:
        c.drawString(60, y, line)
        y -= 22
    c.save()

# Vertical writing on the -V CMaps (registered last: they replace the -H fonts by name): an English title above, columns right to left, a
# page number below.
vertical = {
    "ja": ("HeiseiMin-W3", "Quarterly Report", ["縦書きの報告書です。", "東京と大阪の売上を比べました。", "合計は1,250台でした。", "来期も同じ方法で調べます。"]),
    "zh": ("STSong-Light", "Quarterly Report", ["这是竖排的季度报告。", "我们比较了北京和上海的销售数据。", "长期走势见下一页。"]),
}
for key, (font, title, columns) in vertical.items():
    cid = UnicodeCIDFont(font, isVertical=True)
    pdfmetrics.registerFont(cid)
    c = canvas.Canvas(f"{out}/reportlab-vertical-{key}.pdf", invariant=1)
    c.setFont("Helvetica-Bold", 16)
    c.drawString(60, 790, title)
    c.setFont(font, 14)
    x = 520
    for line in columns:
        c.drawString(x, 760, line)
        x -= 28
    c.setFont("Helvetica", 10)
    c.drawString(290, 60, "- 1 -")
    c.save()
