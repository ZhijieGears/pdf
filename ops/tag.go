package ops

import (
	"bytes"
	"fmt"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// tag makes the document a tagged PDF (ISO 32000-1 14.7, 14.8): each text object (BT to ET) of a page's content is
// marked content with an MCID and a P structure element under one Document element, in content order; the
// structure tree's parent tree maps each page's MCIDs to their elements, and MarkInfo says the file is marked. A
// file that already has a structure tree keeps it. Text in form XObjects is not tagged.
func (d *Doc) tag(lang string) error {
	cat := d.Catalog()
	if cat["StructTreeRoot"] != nil {
		return nil
	}
	rootRef, err := d.Ctx.IndRefForNewObject(types.Dict{"Type": types.Name("StructTreeRoot")})
	if err != nil {
		return err
	}
	docElem := types.Dict{"Type": types.Name("StructElem"), "S": types.Name("Document"), "P": *rootRef}
	docRef, err := d.Ctx.IndRefForNewObject(docElem)
	if err != nil {
		return err
	}
	var kids types.Array
	var nums types.Array
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, true)
		if err != nil {
			return err
		}
		var out bytes.Buffer
		var elems types.Array
		open := false
		eachOpSpan(pg.Content, contentArgs, func(op string, _ []tok, span []byte) {
			switch {
			case op == "BT" && !open:
				out.WriteString(fmt.Sprintf("/P <</MCID %d>> BDC\n", len(elems)))
				out.Write(span)
				out.WriteByte('\n')
				open = true
				elem := types.Dict{"Type": types.Name("StructElem"), "S": types.Name("P"), "P": *docRef, "Pg": *pg.Ref, "K": types.Integer(len(elems))}
				ref, rerr := d.Ctx.IndRefForNewObject(elem)
				if rerr != nil {
					err = rerr
					return
				}
				elems = append(elems, *ref)
				kids = append(kids, *ref)
				return
			case op == "ET" && open:
				out.Write(span)
				out.WriteString("\nEMC\n")
				open = false
				return
			}
			out.Write(span)
			out.WriteByte('\n')
		})
		if err != nil {
			return err
		}
		if open {
			out.WriteString("\nEMC")
		}
		if len(elems) == 0 {
			continue
		}
		content, err := stream(d.Ctx, out.Bytes(), nil)
		if err != nil {
			return err
		}
		pg.Dict["Contents"] = *content
		pg.Dict["StructParents"] = types.Integer(n - 1)
		nums = append(nums, types.Integer(n-1), elems)
	}
	docElem["K"] = kids
	root := d.Dict(*rootRef)
	root["K"] = *docRef
	root["ParentTree"] = types.Dict{"Nums": nums}
	root["ParentTreeNextKey"] = types.Integer(d.Pages)
	cat["StructTreeRoot"] = *rootRef
	cat["MarkInfo"] = types.Dict{"Marked": types.Boolean(true)}
	if lang != "" {
		cat["Lang"] = types.StringLiteral(escapeLiteral(lang))
	}
	return nil
}
