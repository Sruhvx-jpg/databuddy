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
import { isApiClientError, login } from "@/lib/api-client";
import { loginSchema } from "./schemas";

interface LoginFieldErrors {
  readonly identifier?: string | undefined;
  readonly password?: string | undefined;
}

interface BannerState {
  readonly tone: AlertBannerTone;
  readonly title: string;
  readonly message: string;
}

export function LoginForm() {
  const router = useRouter();
  const [identifier, setIdentifier] = useState("");
  const [password, setPassword] = useState("");
  const [fieldErrors, setFieldErrors] = useState<LoginFieldErrors>({});
  const [banner, setBanner] = useState<BannerState | null>(null);
  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(
    event: SyntheticEvent<HTMLFormElement>,
  ): Promise<void> {
    event.preventDefault();
    setBanner(null);

    const parsed = loginSchema.safeParse({ identifier, password });
    if (!parsed.success) {
      let identifierError: string | undefined;
      let passwordError: string | undefined;

      for (const issue of parsed.error.issues) {
        const field = issue.path[0];
        if (field === "identifier" && identifierError === undefined) {
          identifierError = issue.message;
        } else if (field === "password" && passwordError === undefined) {
          passwordError = issue.message;
        }
      }

      setFieldErrors({
        identifier: identifierError,
        password: passwordError,
      });
      return;
    }

    setFieldErrors({});
    setSubmitting(true);

    try {
      await login({
        identifier: parsed.data.identifier,
        password: parsed.data.password,
      });
      router.replace("/agent");
    } catch (err: unknown) {
      if (isApiClientError(err)) {
        if (
          err.status === 401 ||
          err.code === "INVALID_CREDENTIALS" ||
          err.code === "UNAUTHORIZED"
        ) {
          setBanner({
            tone: "error",
            title: "Sign in failed",
            message: "Invalid email, username, or password.",
          });
        } else if (err.status === 429 || err.code === "TOO_MANY_REQUESTS") {
          setBanner({
            tone: "warning",
            title: "Too many sign-in attempts",
            message: err.message,
          });
        } else {
          setBanner({
            tone: "error",
            title: "Sign in failed",
            message: err.message,
          });
        }
      } else {
        setBanner({
          tone: "error",
          title: "Sign in failed",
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
          Sign in to Databuddy
        </CardTitle>
        <p className="mt-1 mb-0 text-sm text-[#115e59]">
          Use your Gmail address or username to continue.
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
            label="Gmail or username"
            htmlFor="login-identifier"
            required
            error={fieldErrors.identifier}
          >
            <Input
              id="login-identifier"
              name="identifier"
              type="text"
              autoComplete="username"
              placeholder="you@gmail.com or username"
              value={identifier}
              disabled={submitting}
              invalid={fieldErrors.identifier !== undefined}
              onChange={(event) => {
                setIdentifier(event.target.value);
              }}
            />
          </FormField>

          <FormField
            label="Password"
            htmlFor="login-password"
            required
            error={fieldErrors.password}
          >
            <PasswordInput
              id="login-password"
              name="password"
              autoComplete="current-password"
              placeholder="Enter your password"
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
            Sign in
          </Button>
        </CardContent>

        <CardFooter className="justify-center">
          <p className="m-0 text-sm text-[#115e59]">
            New to Databuddy?{" "}
            <Link
              href="/signup"
              className="font-semibold text-[#ea580c] hover:text-[#f97316] underline-offset-2 hover:underline db-focus-ring"
            >
              Create an account
            </Link>
          </p>
        </CardFooter>
      </form>
    </Card>
  );
}
