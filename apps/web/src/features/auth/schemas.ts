import { z } from "zod";

export const signupSchema = z.object({
  email: z
    .string()
    .trim()
    .min(1, "Gmail address is required.")
    .max(254, "Gmail address must be 254 characters or fewer.")
    .pipe(z.email("Please enter a valid Gmail address.")),
  username: z
    .string()
    .trim()
    .min(3, "Username must be between 3 and 32 characters.")
    .max(32, "Username must be between 3 and 32 characters.")
    .regex(
      /^[A-Za-z0-9_-]+$/,
      "Username may only contain letters, numbers, underscores, and hyphens.",
    ),
  password: z
    .string()
    .min(8, "Password must be between 8 and 128 characters.")
    .max(128, "Password must be between 8 and 128 characters.")
    .refine(
      (value) => /[A-Za-z]/.test(value) && /\d/.test(value),
      "Password must include at least one letter and one number.",
    ),
});

export type SignupFormValues = z.infer<typeof signupSchema>;

export const loginSchema = z.object({
  identifier: z.string().trim().min(1, "Enter your Gmail address or username."),
  password: z.string().min(1, "Password is required."),
});

export type LoginFormValues = z.infer<typeof loginSchema>;
