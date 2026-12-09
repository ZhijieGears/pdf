package ops

import "github.com/ZhijieGears/pdf/gen"

// ogen v1.27.0 generates no constants for an x-extensible-enum (contract/openapi.yaml FileProblem, FontMapping).
const (
	ProblemNotPDF       gen.FileProblem = "not_pdf"
	ProblemTooLarge     gen.FileProblem = "too_large"
	ProblemTooManyPages gen.FileProblem = "too_many_pages"
	ProblemPassword     gen.FileProblem = "password"
	ProblemMalformed    gen.FileProblem = "malformed"
	ProblemPageRange    gen.FileProblem = "page_range"
	ProblemPermissions  gen.FileProblem = "permissions"
	ProblemImage        gen.FileProblem = "image"
	ProblemExtraction   gen.FileProblem = "extraction_denied"
)

var Problems = []gen.FileProblem{ProblemNotPDF, ProblemTooLarge, ProblemTooManyPages, ProblemPassword, ProblemMalformed, ProblemPageRange, ProblemPermissions, ProblemImage, ProblemExtraction, ProblemFormValue}

// Repairs are the values of Repaired (contract/openapi.yaml).
var Repairs = []gen.Repaired{RepairXref, RepairStreamLength, RepairTruncated}

var FontMappings = []gen.FontMapping{"to_unicode", "encoding", "identity", "collection", "none"}

type RequestError struct{ Detail string }

func (e *RequestError) Error() string { return e.Detail }
