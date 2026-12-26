"use client";

import {
  AlertBanner,
  Button,
  Card,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
  FormField,
  Input,
  PasswordInput,
  type AlertBannerTone,
} from "@databuddy/ui";
import { ArrowRight } from "lucide-react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, type SyntheticEvent } from "react";
import { isApiClientError, signup } from "@/lib/api-client";
import { signupSchema } from "./schemas";

interface SignupFieldErrors {
  readonly email?: string | undefined;
  readonly username?: string | undefined;
  readonly password?: string | undefined;
}

interface BannerState {
  readonly tone: AlertBannerTone;
  readonly title: string;
  readonly message: string;
}

export function SignupForm() {
  const router = useRouter();
  const [email, setEmail] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [fieldErrors, setFieldErrors] = useState<SignupFieldErrors>({});
  const [banner, setBanner] = useState<BannerState | null>(null);
  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(
    event: SyntheticEvent<HTMLFormElement>,
  ): Promise<void> {
    event.preventDefault();
    setBanner(null);

    const parsed = signupSchema.safeParse({ email, username, password });
    if (!parsed.success) {
      let emailError: string | undefined;
      let usernameError: string | undefined;
      let passwordError: string | undefined;

      for (const issue of parsed.error.issues) {
        const field = issue.path[0];
        if (field === "email" && emailError === undefined) {
          emailError = issue.message;
        } else if (field === "username" && usernameError === undefined) {
          usernameError = issue.message;
        } else if (field === "password" && passwordError === undefined) {
          passwordError = issue.message;
        }
      }

      setFieldErrors({
        email: emailError,
        username: usernameError,
        password: passwordError,
      });
      return;
    }

    setFieldErrors({});
    setSubmitting(true);

    try {
      await signup({
        email: parsed.data.email.toLowerCase(),
        username: parsed.data.username,
        password: parsed.data.password,
      });
      router.replace("/agent");
    } catch (err: unknown) {
      if (isApiClientError(err)) {
        if (err.code === "EMAIL_CONFLICT") {
          setBanner({
            tone: "error",
            title: "Email already registered",
            message: err.message,
          });
        } else if (err.code === "USERNAME_CONFLICT") {
          setBanner({
            tone: "error",
            title: "Username unavailable",
            message: err.message,
          });
        } else if (err.code === "TOO_MANY_REQUESTS" || err.status === 429) {
          setBanner({
            tone: "warning",
            title: "Too many attempts",
            message: err.message,
          });
        } else {
          setBanner({
            tone: "error",
            title: "Unable to create account",
            message: err.message,
          });
        }
      } else {
        setBanner({
          tone: "error",
          title: "Unable to create account",
          message: "Something went wrong. Please try again.",
        });
      }
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Card className="w-full max-w-[420px]">
      <CardHeader>
        <CardTitle as="h1" className="text-xl font-semibold text-[#134e4a]">
          Create your account
        </CardTitle>
        <p className="mt-1 mb-0 text-sm text-[#115e59]">
          Sign up with your Gmail address and unique username.
        </p>
      </CardHeader>

      <form
        noValidate
        onSubmit={(event) => {
          void handleSubmit(event);
        }}
      >
        <CardContent className="flex flex-col gap-4">
          {banner !== null && (
            <AlertBanner
              tone={banner.tone}
              title={banner.title}
              message={banner.message}
            />
          )}

          <FormField
            label="Gmail address"
            htmlFor="signup-email"
            required
            error={fieldErrors.email}
          >
            <Input
              id="signup-email"
              name="email"
              type="email"
              autoComplete="email"
              placeholder="you@gmail.com"
              value={email}
              disabled={submitting}
              invalid={fieldErrors.email !== undefined}
              onChange={(event) => {
                setEmail(event.target.value);
              }}
            />
          </FormField>

          <FormField
            label="Username"
            htmlFor="signup-username"
            required
            hint="3–32 characters: letters, numbers, underscores, or hyphens."
            error={fieldErrors.username}
          >
            <Input
              id="signup-username"
              name="username"
              type="text"
              autoComplete="username"
              placeholder="analytics_user"
              value={username}
              disabled={submitting}
              invalid={fieldErrors.username !== undefined}
              onChange={(event) => {
                setUsername(event.target.value);
              }}
            />
          </FormField>

          <FormField
            label="Password"
            htmlFor="signup-password"
            required
            hint="At least 8 characters with at least one letter and one number."
            error={fieldErrors.password}
          >
            <PasswordInput
              id="signup-password"
              name="password"
              autoComplete="new-password"
              placeholder="Create a strong password"
              value={password}
              disabled={submitting}
              invalid={fieldErrors.password !== undefined}
              onChange={(event) => {
                setPassword(event.target.value);
              }}
            />
          </FormField>

          <Button
            type="submit"
            variant="primary"
            size="md"
            loading={submitting}
            rightIcon={<ArrowRight size={16} />}
            className="w-full mt-1"
          >
            Create account
          </Button>
        </CardContent>

        <CardFooter className="justify-center">
          <p className="m-0 text-sm text-[#115e59]">
            Already have an account?{" "}
            <Link
              href="/login"
              className="font-semibold text-[#ea580c] hover:text-[#f97316] underline-offset-2 hover:underline db-focus-ring"
            >
              Sign in
            </Link>
          </p>
        </CardFooter>
      </form>
    </Card>
  );
}
