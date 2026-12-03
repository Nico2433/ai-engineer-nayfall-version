# Run from this folder (python3 generate_icon.py) to rewrite icon.svg, icon-tray.svg and icon-glyph.svg; the PNGs and icon.ico
# are exported from them with rsvg-convert and ImageMagick (see ../../../docs).
import math,sys
C=128;RO=124;RR=102;RH=76;N=8
base=360/N
rootHalf=17;tipHalf=11  # degrees
def pt(r,a):
    a=math.radians(a-90);return (C+r*math.cos(a),C+r*math.sin(a))
d=""
for i in range(N):
    a=i*base
    p=[pt(RR,a-rootHalf),pt(RO,a-tipHalf),pt(RO,a+tipHalf),pt(RR,a+rootHalf)]
    nxt=pt(RR,a+base-rootHalf)
    if i==0: d+="M%.2f %.2f "%p[0]
    d+="L%.2f %.2f L%.2f %.2f L%.2f %.2f "%(p[1]+p[2]+p[3])
    d+="A%d %d 0 0 1 %.2f %.2f "%(RR,RR,*nxt)
d+="Z "
d+="M%.2f %.2f A%d %d 0 1 0 %.2f %.2f A%d %d 0 1 0 %.2f %.2f Z"%(C+RH,C,RH,RH,C-RH,C,RH,RH,C+RH,C)
K=1.22;x0=128-93*K/2;y0=128-34*K
A="M%g %g h16 l%g 68 h-17 l-4 -14 h-22 l-4 14 h-17 Z M%g %g h13 l6.5 24 h-26 Z"%(x0+24,y0,0,0,0)
# explicit polygon instead
def poly(pts,ox,oy): return "M"+" L".join("%.1f %.1f"%(ox+x*K,oy+y*K) for x,y in pts)+" Z"
Aouter=[(0,68),(24,0),(40,0),(64,68),(47,68),(43,54),(21,54),(17,68)]
Ahole=[(25.5,41),(38.5,41),(32,17)]
letters=poly(Aouter,x0,y0)+" "+poly(Ahole,x0,y0)+" M%.1f %.1f h%.1f v%.1f h-%.1f Z"%(x0+76*K,y0,17*K,68*K,17*K)
def svg(tile,fg,bg=None):
    s='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">\n'
    if bg: s+='  <rect width="256" height="256" rx="48" fill="%s"/>\n'%bg
    s+='  <g%s>\n'%(' transform="translate(12.8 12.8) scale(.9)"' if bg else '')
    s+='  <path fill="%s" fill-rule="evenodd" d="%s"/>\n'%(fg,d)
    s+='  <path fill="%s" fill-rule="evenodd" d="%s"/>\n  </g>\n</svg>\n'%(fg,letters)
    return s
open("icon.svg","w").write(svg(1,"#000000","#ffffff"))
open("icon-tray.svg","w").write(svg(0,"#ffffff"))
open("icon-glyph.svg","w").write(svg(0,"#000000"))
