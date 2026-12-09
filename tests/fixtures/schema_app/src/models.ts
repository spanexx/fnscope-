export interface User {
  id: string;
  email: string;
  createdAt: Date;
}

export function findUser(id: string): User {
  return { id, email: "user@example.com", createdAt: new Date() };
}

export function createUser(email: string): User {
  return { id: "new", email, createdAt: new Date() };
}

export function deleteUser(id: string): void {
  return;
}
