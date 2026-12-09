package ops
import ("testing";"bytes";"fmt";"regexp")
func mk() []byte {
 var b bytes.Buffer
 b.WriteString("%PDF-1.7\n")
 offs:=[]int{}
 objs:=[]string{"<< /Type /Catalog /Pages 2 0 R >>","<< /Type /Pages /Kids [3 0 R] /Count 1 >>","<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>","<< /Length 44 >>\nstream\nBT /F1 12 Tf 72 700 Td (Hello Repair) Tj ET\nendstream"}
 for i,o:=range objs { offs=append(offs,b.Len()); fmt.Fprintf(&b,"%d 0 obj\n%s\nendobj\n",i+1,o) }
 x:=b.Len(); fmt.Fprintf(&b,"xref\n0 5\n0000000000 65535 f\r\n"); for _,o:=range offs{fmt.Fprintf(&b,"%010d 00000 n\r\n",o)}
 fmt.Fprintf(&b,"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n",x)
 return b.Bytes()
}
func TestZZ(t *testing.T){
 good:=mk()
 variants:=map[string][]byte{}
 variants["good"]=good
 variants["shifted offsets"]=regexp.MustCompile(`(?m)^0000000(\d\d\d) 00000 n`).ReplaceAllFunc(good,func(m []byte)[]byte{return append([]byte("0000000"),append([]byte(fmt.Sprintf("%03d",(int(m[7]-'0')*100+int(m[8]-'0')*10+int(m[9]-'0'))+7)),m[10:]...)...)})
 i:=bytes.Index(good,[]byte("xref\n0 5")); variants["no xref"]=append([]byte{},good[:i]...)
 variants["truncated"]=good[:len(good)-150]
 variants["wrong length"]=bytes.Replace(good,[]byte("/Length 44"),[]byte("/Length 30"),1)
 variants["wrong length long"]=bytes.Replace(good,[]byte("/Length 44"),[]byte("/Length 90"),1)
 for k,v:=range variants{ d,p:=Open(v,"",DefaultLimits()); s:=""; if d!=nil { r,_:=ExtractText(v,"",DefaultLimits(),TextOptions{}); if len(r.Pages)>0&&len(r.Pages[0].Lines)>0{s=r.Pages[0].Lines[0].Text}; for _,n:=range d.Ctx.ValidationReport().Notices(){s+=" | "+n.Message} }; t.Log(k,":",p,s)}
}
