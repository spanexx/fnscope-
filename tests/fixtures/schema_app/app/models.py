from pydantic import BaseModel


class Customer(BaseModel):
    id: str
    email: str
    display_name: str | None = None


def load_customer(customer_id: str) -> Customer:
    return Customer(id=customer_id, email="customer@example.com")
