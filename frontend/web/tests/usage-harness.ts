import '../src/app.css';
import '../src/features/dashboard/components/DashboardShell.css';
import { mount } from 'svelte';
import UsagePage from '../src/features/usage/ui/UsagePage.svelte';

mount(UsagePage, { target: document.getElementById('app')! });
