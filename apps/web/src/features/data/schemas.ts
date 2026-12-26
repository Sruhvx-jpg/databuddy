import { z } from "zod";

export const connectS3Schema = z.object({
  name: z
    .string()
    .trim()
    .min(1, "Dataset name is required.")
    .max(120, "Dataset name must be 120 characters or fewer."),
  endpoint: z
    .string()
    .trim()
    .min(1, "Endpoint URL is required.")
    .pipe(z.url("Enter a valid HTTPS or HTTP endpoint URL.")),
  bucket: z.string().trim().min(1, "Bucket name is required."),
  region: z.string().trim().min(1, "Region is required."),
  accessKeyId: z.string().trim().min(1, "Access key ID is required."),
  secretAccessKey: z.string().min(1, "Secret access key is required."),
  objectKey: z.string().trim().min(1, "Object key is required."),
});

export type ConnectS3FormValues = z.infer<typeof connectS3Schema>;

export const connectSqlSchema = z.object({
  name: z
    .string()
    .trim()
    .min(1, "Dataset name is required.")
    .max(120, "Dataset name must be 120 characters or fewer."),
  kind: z.enum(["postgres", "mysql", "sqlite"]),
  uri: z.string().trim().min(1, "Connection URI is required."),
  tableName: z
    .string()
    .trim()
    .min(1, "Table name is required.")
    .max(128, "Table name must be 128 characters or fewer."),
});

export type ConnectSqlFormValues = z.infer<typeof connectSqlSchema>;
