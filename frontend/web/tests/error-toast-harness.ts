import '../src/app.css';
import '../src/features/dashboard/components/DashboardShell.css';
import { mount } from 'svelte';
import ErrorToastHarness from './error-toast-harness.svelte';

mount(ErrorToastHarness, { target: document.getElementById('app')! });
