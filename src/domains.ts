import { getToken } from "./auth";

const API_URL = "https://plop.so";

function requireToken(): string {
  const token = getToken();
  if (!token) {
    console.error("Not logged in. Run: plop login");
    process.exit(1);
  }
  return token;
}

function openUrl(url: string): void {
  const cmd = process.platform === "win32" ? ["cmd", "/c", "start", url]
    : process.platform === "darwin" ? ["open", url]
    : ["xdg-open", url];
  Bun.spawn(cmd);
}

interface Domain {
  hostname: string;
  status: string;
  record: { type: string; name: string; value: string };
  errors: string[];
}

function printSetup(domain: Domain): void {
  if (domain.status === "pending") {
    const { type, name, value } = domain.record;
    console.log(`  Add this DNS record. On Cloudflare, set it to DNS only.`);
    console.log(`    ${type}  ${name}  ${value}`);
  }
  if (domain.status === "inactive") {
    console.log(`  Not set up. Run: plop domains add ${domain.hostname}`);
  }
  for (const error of domain.errors) console.log(`  ${error}`);
}

export async function addDomain(hostname: string): Promise<void> {
  const token = requireToken();

  const res = await fetch(`${API_URL}/api/domains`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ hostname }),
  });

  if (!res.ok) {
    try {
      const body = (await res.json()) as { error: string };
      console.error(body.error);
    } catch {
      console.error(`Add domain failed (${res.status})`);
    }
    process.exit(1);
  }

  const domain = (await res.json()) as Domain | { checkout_url: string };
  if ("checkout_url" in domain) {
    console.log(`Custom domains are $5/month each. Pay here to add ${hostname}:`);
    console.log(`  ${domain.checkout_url}`);
    console.log(`\nThen run plop domains to see the DNS record it needs.`);
    openUrl(domain.checkout_url);
    return;
  }
  console.log(`${domain.hostname} [${domain.status}]`);
  printSetup(domain);
  if (domain.status !== "active") {
    console.log(`\nIt goes live by itself once the record is visible. Check with: plop domains`);
  }
}

export async function removeDomain(hostname: string): Promise<void> {
  const token = requireToken();

  const res = await fetch(`${API_URL}/api/domains`, {
    method: "DELETE",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ hostname }),
  });

  if (!res.ok) {
    try {
      const body = (await res.json()) as { error: string };
      console.error(body.error);
    } catch {
      console.error(`Remove domain failed (${res.status})`);
    }
    process.exit(1);
  }

  const data = (await res.json()) as { message: string };

  console.log(data.message);
}

export async function setDefaultDomain(hostname: string): Promise<void> {
  const token = requireToken();

  const res = await fetch(`${API_URL}/api/domains/default`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ hostname }),
  });

  if (!res.ok) {
    try {
      const body = (await res.json()) as { error: string };
      console.error(body.error);
    } catch {
      console.error(`Set default domain failed (${res.status})`);
    }
    process.exit(1);
  }

  const { defaultHostname } = (await res.json()) as { defaultHostname: string };
  console.log(`New plops will use https://${defaultHostname}`);
}

export async function listDomains(): Promise<void> {
  const token = requireToken();

  const res = await fetch(`${API_URL}/api/domains`, {
    method: "GET",
    headers: { Authorization: `Bearer ${token}` },
  });

  if (!res.ok) {
    try {
      const body = (await res.json()) as { error: string };
      console.error(body.error);
    } catch {
      console.error(`List domains failed (${res.status})`);
    }
    process.exit(1);
  }

  const data = (await res.json()) as {
    defaultHostname: string | null;
    subdomain: { name: string; url: string } | null;
    customDomains: Domain[];
  };

  const mark = (url: string) =>
    url === `https://${data.defaultHostname}` ? " (default for new plops)" : "";

  if (data.subdomain) {
    console.log(`Subdomain: ${data.subdomain.url}${mark(data.subdomain.url)}`);
  } else {
    console.log("Subdomain: (none — run plop claim <username>)");
  }

  if (data.customDomains.length > 0) {
    console.log(`\nCustom domains:`);
    for (const d of data.customDomains) {
      console.log(`  ${d.hostname} [${d.status}]${mark(`https://${d.hostname}`)}`);
      printSetup(d);
    }
  } else {
    console.log("\nCustom domains: (none)");
  }
}
