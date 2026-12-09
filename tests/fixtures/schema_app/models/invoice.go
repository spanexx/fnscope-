package models

type Invoice struct {
	ID     string
	Total  float64
	Paid   bool
}

func SaveInvoice(invoice Invoice) error {
	return nil
}
