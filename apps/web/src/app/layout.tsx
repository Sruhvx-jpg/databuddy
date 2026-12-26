import type { Metadata } from "next";
import type { ReactNode } from "react";
import "./globals.css";

export const metadata: Metadata = {
  title: "Databuddy",
  description: "Databuddy data analysis workspace",
};

export interface RootLayoutProps {
  readonly children: ReactNode;
}

export default function RootLayout({ children }: RootLayoutProps) {
  return (
    <html lang="en">
      <body className="min-h-screen bg-[#fbf7ee] text-[#134e4a] antialiased">
        {children}
      </body>
    </html>
  );
}
