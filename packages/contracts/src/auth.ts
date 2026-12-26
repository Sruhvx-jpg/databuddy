export interface SignupRequest {
  readonly email: string;
  readonly username: string;
  readonly password: string;
}

export interface LoginRequest {
  readonly identifier: string;
  readonly password: string;
}

export interface AuthUser {
  readonly id: string;
  readonly email: string;
  readonly username: string;
  readonly creditsBalance: number;
  readonly createdAt: string;
}

export interface AuthSessionResponse {
  readonly user: AuthUser;
}
